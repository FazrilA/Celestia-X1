#include "ipc_client.hpp"

#include <QElapsedTimer>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaProperty>
#include <QSignalSpy>
#include <QTest>
#include <QUuid>

namespace {
QString uniquePipeName() {
    return QStringLiteral("\\\\.\\pipe\\CelestiaIpcTest-%1-%2")
        .arg(QCoreApplication::applicationPid())
        .arg(QUuid::createUuid().toString(QUuid::WithoutBraces));
}

// All server I/O has a deadline and drains cancellation before stack buffers die.
class TestPipe {
public:
    explicit TestPipe(const QString &name) {
        handle = CreateNamedPipeW(reinterpret_cast<LPCWSTR>(name.utf16()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1, 4096, 4096, 0, nullptr);
    }
    ~TestPipe() { close(); }
    void close() {
        if (handle != INVALID_HANDLE_VALUE) CloseHandle(handle);
        handle = INVALID_HANDLE_VALUE;
    }
    bool accept() {
        OVERLAPPED ov{};
        ov.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        if (!ov.hEvent) return false;
        bool ok = ConnectNamedPipe(handle, &ov);
        if (!ok) {
            const DWORD error = GetLastError();
            if (error == ERROR_PIPE_CONNECTED) ok = true;
            else if (error == ERROR_IO_PENDING) {
                const DWORD ready = WaitForSingleObject(ov.hEvent, 3000);
                if (ready != WAIT_OBJECT_0) CancelIoEx(handle, &ov);
                DWORD ignored = 0;
                ok = GetOverlappedResult(handle, &ov, &ignored, TRUE) && ready == WAIT_OBJECT_0;
            }
        }
        CloseHandle(ov.hEvent);
        return ok;
    }
    QByteArray readLine(DWORD timeout = 3000) {
        while (!buffer.contains('\n')) {
            char chunk[4096];
            OVERLAPPED ov{};
            ov.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
            if (!ov.hEvent) return {};
            DWORD bytes = 0;
            bool ok = ReadFile(handle, chunk, sizeof(chunk), &bytes, &ov);
            if (!ok && GetLastError() == ERROR_IO_PENDING) {
                const DWORD ready = WaitForSingleObject(ov.hEvent, timeout);
                if (ready != WAIT_OBJECT_0) CancelIoEx(handle, &ov);
                ok = GetOverlappedResult(handle, &ov, &bytes, TRUE) && ready == WAIT_OBJECT_0;
            }
            CloseHandle(ov.hEvent);
            if (!ok || !bytes) return {};
            buffer.append(chunk, bytes);
        }
        const auto end = buffer.indexOf('\n');
        const auto line = buffer.first(end);
        buffer.remove(0, end + 1);
        return line;
    }
    bool writeLine(const QByteArray &line) {
        const auto payload = line + '\n';
        OVERLAPPED ov{};
        ov.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        if (!ov.hEvent) return false;
        DWORD written = 0;
        bool ok = WriteFile(handle, payload.constData(), static_cast<DWORD>(payload.size()), &written, &ov);
        if (!ok && GetLastError() == ERROR_IO_PENDING) {
            const DWORD ready = WaitForSingleObject(ov.hEvent, 1000);
            if (ready != WAIT_OBJECT_0) CancelIoEx(handle, &ov);
            ok = GetOverlappedResult(handle, &ov, &written, TRUE) && ready == WAIT_OBJECT_0;
        }
        CloseHandle(ov.hEvent);
        return ok && written == payload.size();
    }
    HANDLE handle{INVALID_HANDLE_VALUE};
private:
    QByteArray buffer;
};

QJsonObject object(const QByteArray &line) {
    return QJsonDocument::fromJson(line).object();
}

QMetaMethod notifySignal(const char *property) {
    const auto &meta = IpcClient::staticMetaObject;
    return meta.property(meta.indexOfProperty(property)).notifySignal();
}
}

class IpcClientTest : public QObject {
    Q_OBJECT
private slots:
    void manualAppRefreshCoalescesAndKeepsLatestSearch() {
        const auto name = uniquePipeName();
        TestPipe server(name);
        IpcClient client(name, nullptr);
        QSignalSpy status(&client, &IpcClient::appIndexStatusChanged);
        client.start();
        QVERIFY(server.accept());
        QTRY_VERIFY_WITH_TIMEOUT(client.connected(), 3000);
        QCOMPARE(object(server.readLine()).value("type").toString(), "hello");
        client.searchApps("new app");
        QCOMPARE(object(server.readLine()).value("query").toString(), "new app");
        client.refreshApps();
        QVERIFY(client.appIndexRefreshing());
        QVERIFY(client.appIndexError().isEmpty());
        QCOMPARE(object(server.readLine()).value("type").toString(), "refresh_apps");
        client.refreshApps();
        QVERIFY(server.readLine(50).isEmpty());
        QVERIFY(server.writeLine(R"({"type":"app_index_status","refreshing":true,"error":""})"));
        QVERIFY(server.writeLine(R"({"type":"launcher_results","query":"old","items":[{"name":"stale"}]})"));
        QVERIFY(server.writeLine(R"({"type":"launcher_results","query":"new app","items":[{"name":"New App"}]})"));
        QVERIFY(server.writeLine(R"({"type":"app_index_status","refreshing":false,"error":""})"));
        QTRY_VERIFY(!client.appIndexRefreshing());
        QTRY_COMPARE(client.launcherResults().size(), 1);
        QCOMPARE(client.launcherResults().first().toMap().value("name").toString(), "New App");
        client.refreshApps();
        QCOMPARE(object(server.readLine()).value("type").toString(), "refresh_apps");
        QVERIFY(server.writeLine(R"({"type":"app_index_status","refreshing":false,"error":"Scan failed"})"));
        QTRY_COMPARE(client.appIndexError(), "Scan failed");
        QVERIFY(!client.appIndexRefreshing());
        QCOMPARE(client.launcherResults().first().toMap().value("name").toString(), "New App");
        client.refreshApps();
        QVERIFY(client.appIndexRefreshing());
        QVERIFY(client.appIndexError().isEmpty());
        QCOMPARE(object(server.readLine()).value("type").toString(), "refresh_apps");
        server.close();
        QTRY_VERIFY_WITH_TIMEOUT(!client.connected(), 3000);
        QVERIFY(!client.appIndexRefreshing());
        QVERIFY(client.appIndexError().contains("interrupted"));
        QVERIFY(status.count() >= 5);
        client.stop();
    }

    void disconnectedAppRefreshCanBeRetried() {
        IpcClient client(uniquePipeName(), nullptr);
        client.refreshApps();
        QVERIFY(!client.appIndexRefreshing());
        QVERIFY(!client.appIndexError().isEmpty());
        client.refreshApps();
        QVERIFY(!client.appIndexRefreshing());
    }

    void appRefreshStatusQueuedBeforeStopCannotRestoreBusyState() {
        const auto name = uniquePipeName();
        TestPipe server(name);
        IpcClient client(name, nullptr);
        client.start();
        QVERIFY(server.accept());
        QTRY_VERIFY_WITH_TIMEOUT(client.connected(), 3000);
        QCOMPARE(object(server.readLine()).value("type").toString(), "hello");
        QVERIFY(server.writeLine(R"({"type":"app_index_status","refreshing":true,"error":""})"));
        QThread::msleep(50); // Let the reader queue a status while GUI delivery is paused.
        client.stop();
        QCoreApplication::processEvents();
        QVERIFY(!client.appIndexRefreshing());
    }

    void shutdownArrivesOnGuiThreadBeforeCleanup() {
        const auto name = uniquePipeName();
        TestPipe server(name);
        IpcClient client(name, nullptr);
        QThread *caller = nullptr;
        connect(&client, &IpcClient::shutdownRequested, &client, [&] {
            caller = QThread::currentThread();
            client.stop();
        });
        client.start();
        QVERIFY(server.accept());
        QCOMPARE(object(server.readLine()).value("type").toString(), QStringLiteral("hello"));
        QVERIFY(server.writeLine(R"({"type":"shutdown"})"));
        QTRY_COMPARE_WITH_TIMEOUT(caller, QCoreApplication::instance()->thread(), 800);
        QVERIFY(!client.connected());
    }

    void appBarReservationWaitsForFirstSnapshot() {
        IpcClient client;
        QSignalSpy layout(&client, &IpcClient::layoutConfigChanged);
        QVERIFY(!client.reserveWorkArea());
        const QVariantMap bar{{"reserve_work_area", false}};
        const QVariantMap config{{"bar", bar}};
        client.applySnapshot({{"config", config}});
        QVERIFY(!client.reserveWorkArea());
        layout.clear();
        client.applySnapshot({});
        QVERIFY(client.reserveWorkArea());
        QCOMPARE(layout.count(), 1);
    }

    void runningAudioAppsOnlyChangeWhenVisibleFieldsChange() {
        IpcClient client;
        QSignalSpy changed(&client, &IpcClient::runningAudioAppsChanged);
        const auto update = [&](const QVariantList &apps) {
            client.applySnapshot({{"running_audio_apps", apps}});
        };
        QVariantMap first{{"pid", 41}, {"exe_name", "first.exe"}, {"device_name", "speaker"}, {"active", true}, {"peak", 0.1}};
        QVariantMap second{{"pid", 72}, {"exe_name", "second.exe"}, {"device_name", "speaker"}, {"active", true}, {"peak", 0.2}};
        update({second, first});
        QCOMPARE(changed.count(), 1);
        QCOMPARE(client.runningAudioApps().first().toMap().value("pid").toInt(), 41);
        first["peak"] = 0.9;
        update({first, second});
        QCOMPARE(changed.count(), 1);
        first["active"] = false;
        update({first, second});
        QCOMPARE(changed.count(), 2);
        update({second});
        QCOMPARE(changed.count(), 3);
        QCOMPARE(client.runningAudioApps().size(), 1);
    }

    void helloPrecedesOrderedCommands() {
        const auto name = uniquePipeName();
        TestPipe server(name);
        QVERIFY(server.handle != INVALID_HANDLE_VALUE);
        IpcClient client(name, nullptr);
        connect(&client, &IpcClient::connectedChanged, &client, [&] {
            if (!client.connected()) return;
            client.setVolume(12);
            client.adjustVolume(3);
            client.toggleMute();
        });
        client.start();
        QVERIFY(server.accept());
        QTRY_VERIFY_WITH_TIMEOUT(client.connected(), 3000);
        QCOMPARE(object(server.readLine()).value("type").toString(), "hello");
        const auto volume = object(server.readLine());
        QCOMPARE(volume.value("type").toString(), "set_volume");
        QCOMPARE(volume.value("percent").toInt(), 12);
        QCOMPARE(object(server.readLine()).value("type").toString(), "adjust_volume");
        QCOMPARE(object(server.readLine()).value("type").toString(), "toggle_mute");
        client.stop(); // A read is still pending; stop must cancel and join it.
        QVERIFY(!client.m_workerThread);
        QVERIFY(!client.connected());
        client.stop();
    }

    void splitSnapshotsAndBatchedLinesStayInOrder() {
        const auto name = uniquePipeName();
        TestPipe server(name);
        IpcClient client(name, nullptr);
        QSignalSpy states(&client, &IpcClient::stateChanged);
        QSignalSpy content(&client, &IpcClient::lyricsContentChanged);
        QSignalSpy toasts(&client, &IpcClient::toastReceived);
        client.start();
        QVERIFY(server.accept());
        QTRY_VERIFY_WITH_TIMEOUT(client.connected(), 3000);
        QCOMPARE(object(server.readLine()).value("type").toString(), "hello");

        QByteArray snapshot = "{\"type\":\"state_snapshot\",\"state\":{\"lyrics\":{\"lines\":[{\"text\":\"";
        const QByteArray text = QByteArray(8191 - snapshot.size(), 'a') + "\xc3\xa9";
        snapshot += text + "\"}]}}}";
        QVERIFY(server.writeLine(snapshot + "\r\n\nnot-json\n" + snapshot +
            "\n{\"type\":\"toast\",\"message\":\"one\"}\n{\"type\":\"toast\",\"message\":\"two\"}"));
        QTRY_COMPARE_WITH_TIMEOUT(toasts.size(), 2, 3000);
        QCOMPARE(toasts.at(0).at(1).toString(), QStringLiteral("one"));
        QCOMPARE(toasts.at(1).at(1).toString(), QStringLiteral("two"));
        QCOMPARE(states.size(), 2);
        QCOMPARE(content.size(), 1);
        QCOMPARE(client.lyricsLines().size(), 1);
        QCOMPARE(client.lyricsLines().first().toMap().value("text").toString(), QString::fromUtf8(text));
    }

    void playbackTicksDoNotInvalidateMediaDetails() {
        IpcClient client(uniquePipeName(), nullptr);
        QSignalSpy title(&client, notifySignal("mediaTitle"));
        QSignalSpy cover(&client, notifySignal("mediaThumbnailUrl"));
        QSignalSpy position(&client, notifySignal("mediaPositionMs"));
        QSignalSpy sync(&client, &IpcClient::mediaChanged);
        QVariantMap media{{"has_media", true}, {"title", "Track"}, {"is_playing", true},
                          {"thumbnail_path", "C:/artwork/cover.png"}, {"duration_ms", 30000}};
        client.applySnapshot({{"media", media}});
        QCOMPARE(client.mediaThumbnailUrl(), QStringLiteral("file:///C:/artwork/cover.png"));
        for (int i = 1; i <= 100; ++i) {
            media["position_ms"] = i * 100;
            client.applyMediaLyricsUpdate(media, {});
        }
        media["position_ms"] = 500;
        client.applySnapshot({{"media", media}});
        client.applyMediaLyricsUpdate(media, {});
        QCOMPARE(client.mediaPositionMs(), 500);
        QCOMPARE(position.size(), 102);
        QCOMPARE(sync.size(), 102);
        QCOMPARE(title.size(), 1);
        QCOMPARE(cover.size(), 1);

        media["is_playing"] = false;
        client.applyMediaLyricsUpdate(media, {});
        QVERIFY(!client.mediaPlaying());
        QCOMPARE(sync.size(), 103);
        media["title"] = "Next";
        media.remove("thumbnail_path");
        client.applySnapshot({{"media", media}});
        QCOMPARE(client.mediaTitle(), QStringLiteral("Next"));
        QVERIFY(client.mediaThumbnailUrl().isEmpty());
        QCOMPARE(sync.size(), 104);
        QCOMPARE(title.size(), 3);
        QCOMPARE(cover.size(), 3);
    }

    void trafficAndMetricsInvalidateOnlyTheirOwnBindings() {
        IpcClient client(uniquePipeName(), nullptr);
        QSignalSpy cpu(&client, notifySignal("cpuHistory"));
        QSignalSpy ram(&client, notifySignal("ramHistory"));
        QSignalSpy traffic(&client, notifySignal("traffic"));
        QSignalSpy combined(&client, &IpcClient::perfChanged);
        QVariantMap perf{{"cpu_percent", 25}, {"cpu_history", QVariantList{0.25}},
                         {"ram_history", QVariantList{0.5}}};
        QVariantMap rates{{"down_kbps", 0}};
        client.applySnapshot({{"perf", perf}, {"traffic", rates}});
        for (int i = 1; i <= 100; ++i) {
            rates["down_kbps"] = i;
            client.applyPerfUpdate(perf, rates);
        }
        QCOMPARE(combined.size(), 101);
        QCOMPARE(traffic.size(), 101);
        QCOMPARE(cpu.size(), 1);
        QCOMPARE(ram.size(), 1);

        perf["cpu_percent"] = 42;
        perf["cpu_history"] = QVariantList{0.42};
        client.applyPerfUpdate(perf, rates);
        client.applySnapshot({{"perf", perf}, {"traffic", rates}});
        QCOMPARE(client.cpuPercent(), 42);
        QCOMPARE(cpu.size(), 2);
        QCOMPARE(traffic.size(), 101);
        QCOMPARE(combined.size(), 102);
    }

    void internetUsageCommandsAndResults() {
        const auto name = uniquePipeName();
        TestPipe server(name);
        QVERIFY(server.handle != INVALID_HANDLE_VALUE);
        IpcClient client(name, nullptr);
        QSignalSpy changed(&client, &IpcClient::internetUsageChanged);
        QSignalSpy cleared(&client, &IpcClient::usageClearFinished);
        client.start();
        QVERIFY(server.accept());
        QTRY_VERIFY(client.connected());
        QCOMPARE(object(server.readLine()).value("type").toString(), "hello");
        client.watchInternetUsage(30);
        const auto watch = object(server.readLine());
        QCOMPARE(watch.value("type").toString(), "watch_internet_usage");
        QCOMPARE(watch.value("days").toInt(), 30);
        QVERIFY(server.writeLine(R"({"type":"internet_usage","days":30,"buckets":[{"start":"2026-12-30","end":"2026-12-30","bytes":{"download":47,"upload":19}}],"apps":[{"name":"Player","download":42,"upload":7}],"app_status":"ready"})"));
        QTRY_COMPARE(changed.count(), 1);
        QCOMPARE(client.internetUsage().value("apps").toList().first().toMap().value("download").toInt(), 42);
        const auto bucket = client.internetUsage().value("buckets").toList().first().toMap();
        QCOMPARE(bucket.value("bytes").toMap().value("download").toInt(), 47);

        client.resetTrafficSession();
        QCOMPARE(object(server.readLine()).value("type").toString(), "reset_traffic_session");
        const int id = client.clearUsageHistory();
        QVERIFY(id > 0);
        const auto clear = object(server.readLine());
        QCOMPARE(clear.value("type").toString(), "clear_usage_history");
        QCOMPARE(clear.value("request_id").toInt(), id);
        QVERIFY(server.writeLine(QJsonDocument(QJsonObject{{"type", "clear_usage_result"},
            {"request_id", id}, {"success", false}}).toJson(QJsonDocument::Compact)));
        QTRY_COMPARE(cleared.count(), 1);
        QCOMPARE(cleared.first(), (QList<QVariant>{id, false}));
        client.watchInternetUsage(0);
        QCOMPARE(object(server.readLine()).value("days").toInt(), 0);
    }

    void nonReadingServerKeepsGuiResponsiveAndQueueBounded() {
        const auto name = uniquePipeName();
        TestPipe server(name);
        QVERIFY(server.handle != INVALID_HANDLE_VALUE);
        IpcClient client(name, nullptr);
        QSignalSpy errors(&client, &IpcClient::toastReceived);
        client.start();
        QVERIFY(server.accept());
        QTRY_VERIFY_WITH_TIMEOUT(client.connected(), 3000);
        QCOMPARE(object(server.readLine()).value("type").toString(), "hello");

        const QByteArray large = QJsonDocument(QJsonObject{{"type", "test"},
            {"data", QString(64 * 1024, QLatin1Char('x'))}}).toJson(QJsonDocument::Compact);
        QElapsedTimer elapsed;
        elapsed.start();
        QVERIFY(client.sendJsonLine(large));
        QVERIFY2(elapsed.elapsed() < 250, "Enqueue waited for the non-reading server");
        QVERIFY(server.writeLine("{\"type\":\"toast\",\"level\":\"info\",\"message\":\"inbound-alive\"}"));
        QTRY_COMPARE_WITH_TIMEOUT(client.lastToast(), QStringLiteral("inbound-alive"), 250);
        DWORD available = 0;
        QTRY_VERIFY_WITH_TIMEOUT(PeekNamedPipe(server.handle, nullptr, 0, nullptr, &available, nullptr)
            && available > 0, 250);
        // Peek may expose the entire pending write, even beyond the configured pipe quota.

        // Timer overruns coalesce under build load; prove useful GUI work, not tick frequency.
        bool commandServiced = false;
        qint64 callbackMs = -1;
        elapsed.restart();
        QVERIFY(QMetaObject::invokeMethod(&client, [&] {
            client.setVolume(42);
            callbackMs = elapsed.elapsed();
            commandServiced = true;
        }, Qt::QueuedConnection));
        QTRY_VERIFY_WITH_TIMEOUT(commandServiced, 250);
        QVERIFY2(callbackMs < 250, "GUI callback could not enqueue a command within 250 ms");
        {
            QMutexLocker lock(&client.m_pipeMutex);
            QVERIFY(client.m_pipe != INVALID_HANDLE_VALUE);
            QVERIFY(!client.m_outbound.empty()); // No server reads have released the pending write.
        }
        for (int i = 0; i < 256; ++i) client.setVolume(i);
        {
            QMutexLocker lock(&client.m_pipeMutex);
            QCOMPARE(client.m_outbound.size(), size_t(128));
            QVERIFY(client.m_outboundBytes <= 1024 * 1024);
        }
        QTRY_VERIFY_WITH_TIMEOUT(errors.size() >= 2, 1000); // Void callers report rejection.
        QCOMPARE(errors.last().at(0).toString(), QStringLiteral("error"));
        elapsed.restart();
        client.stop(); // Cancels a pending write as well as the independent pending read.
        QVERIFY2(elapsed.elapsed() < 500, "Shutdown did not promptly cancel the blocked I/O");
        QVERIFY(!client.m_workerThread);
        QVERIFY(client.m_outbound.empty());
        QCOMPARE(client.m_outboundBytes, 0);
    }

    void timeoutDropsOldCommandsAndReconnectStartsWithHello() {
        const auto name = uniquePipeName();
        TestPipe first(name);
        QVERIFY(first.handle != INVALID_HANDLE_VALUE);
        IpcClient client(name, nullptr);
        QSignalSpy errors(&client, &IpcClient::toastReceived);
        client.start();
        QVERIFY(first.accept());
        QTRY_VERIFY_WITH_TIMEOUT(client.connected(), 3000);
        QCOMPARE(object(first.readLine()).value("type").toString(), "hello");
        const QByteArray large = QJsonDocument(QJsonObject{{"type", "test"},
            {"data", QString(128 * 1024, QLatin1Char('x'))}}).toJson(QJsonDocument::Compact);
        QVERIFY(client.sendJsonLine(large));
        int accepted = 0;
        while (client.sendJsonLine(large)) ++accepted;
        QVERIFY(accepted > 0);
        {
            QMutexLocker lock(&client.m_pipeMutex);
            QVERIFY(client.m_outboundBytes <= 1024 * 1024);
            QVERIFY(client.m_outbound.size() < 128); // Byte bound, not just count bound.
        }
        QTRY_VERIFY_WITH_TIMEOUT(!client.connected(), 2000);
        QTRY_VERIFY_WITH_TIMEOUT(!errors.isEmpty(), 1000);
        {
            QMutexLocker lock(&client.m_pipeMutex);
            QVERIFY(client.m_outbound.empty());
            QCOMPARE(client.m_outboundBytes, 0);
        }
        QVERIFY(!client.sendJsonLine("{\"type\":\"stale_disconnected\"}"));
        first.close();
        TestPipe second(name);
        QVERIFY(second.handle != INVALID_HANDLE_VALUE);
        QVERIFY(second.accept());
        QTRY_VERIFY_WITH_TIMEOUT(client.connected(), 3000);
        QCOMPARE(object(second.readLine()).value("type").toString(), "hello");
        client.setVolume(77);
        const auto fresh = object(second.readLine());
        QCOMPARE(fresh.value("type").toString(), "set_volume");
        QCOMPARE(fresh.value("percent").toInt(), 77);
        QVERIFY(second.readLine(50).isEmpty());
        client.stop();
    }

    void stopDuringConnectAndRestart() {
        IpcClient client(uniquePipeName(), nullptr);
        for (int i = 0; i < 3; ++i) {
            client.start();
            QTest::qWait(10);
            QElapsedTimer elapsed;
            elapsed.start();
            client.stop();
            QVERIFY(elapsed.elapsed() < 500);
            QVERIFY(!client.m_workerThread);
            QVERIFY(!client.m_stopEvent);
            QVERIFY(!client.m_outboundEvent);
        }
    }
};

QTEST_GUILESS_MAIN(IpcClientTest)
#include "ipc_client_test.moc"
