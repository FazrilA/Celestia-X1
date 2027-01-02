#include "win_surface.hpp"

#include <QGuiApplication>
#include <QRegion>
#include <QTest>
#include <QUuid>
#include <QWindow>

class SettingsActivationTest : public QObject {
    Q_OBJECT
private slots:
    void lyricsLayerAndMaskDoNotResetAnUnchangedNativeFrame() {
        WinSurfaceHelper surface;
        QWindow lyrics;
        lyrics.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint);
        lyrics.resize(542, 480);
        surface.configureShellWindow(&lyrics, false, false);
        lyrics.show();
        QCoreApplication::processEvents();
        const auto hwnd = reinterpret_cast<HWND>(lyrics.winId());
        struct FrameChanges : QAbstractNativeEventFilter {
            HWND target;
            int count = 0;
            explicit FrameChanges(HWND hwnd) : target(hwnd) {}
            bool nativeEventFilter(const QByteArray &, void *message, qintptr *) override {
                const auto *msg = static_cast<MSG *>(message);
                if (msg->hwnd == target && msg->message == WM_WINDOWPOSCHANGING
                    && (reinterpret_cast<WINDOWPOS *>(msg->lParam)->flags & SWP_FRAMECHANGED)) ++count;
                return false;
            }
        } changes(hwnd);
        qApp->installNativeEventFilter(&changes);
        const QRectF pill(50.2, 12.2, 100.4, 32.4);
        surface.setSurfaceMask(&lyrics, pill, {});
        QVERIFY(lyrics.mask().contains(pill.toAlignedRect()));
        QVERIFY(!lyrics.mask().contains(QPoint(400, 400)));
        const auto nativeRegion = CreateRectRgn(0, 0, 0, 0);
        QVERIFY(GetWindowRgn(hwnd, nativeRegion) != ERROR);
        QVERIFY(PtInRegion(nativeRegion, qRound(60 * lyrics.devicePixelRatio()), qRound(20 * lyrics.devicePixelRatio())));
        QVERIFY(!PtInRegion(nativeRegion, qRound(400 * lyrics.devicePixelRatio()), qRound(400 * lyrics.devicePixelRatio())));
        DeleteObject(nativeRegion);
        changes.count = 0;
        for (bool expanded : {true, false, true, false}) {
            surface.setLyricsLayerMode(&lyrics, "always_on_top", expanded);
            surface.setSurfaceMask(&lyrics, pill, {});
            QCOMPARE(lyrics.winId(), reinterpret_cast<WId>(hwnd));
            QVERIFY(lyrics.isVisible());
        }
        QCOMPARE(changes.count, 0);
        for (bool expanded : {true, false}) {
            surface.setLyricsLayerMode(&lyrics, "normal", expanded);
            QCOMPARE(bool(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST), expanded);
        }
        surface.setLyricsLayerMode(&lyrics, "desktop", false);
        QVERIFY(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_NOACTIVATE);
        surface.setLyricsLayerMode(&lyrics, "always_on_top", false);
        QVERIFY(!(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_NOACTIVATE));
        surface.setLyricsClickThrough(&lyrics, true);
        QVERIFY(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TRANSPARENT);
        qApp->removeNativeEventFilter(&changes);
    }

    void barKeepsSettingsActiveAndNativeToggleMinimizes() {
        WinSurfaceHelper surface;
        QWindow settings, bar;
        settings.setObjectName(QStringLiteral("celestiaShellSettings"));
        settings.setFlags(Qt::Window | Qt::FramelessWindowHint);
        bar.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint);
        settings.setGeometry(100, 100, 300, 200);
        bar.setGeometry(100, 320, 300, 40);
        surface.configureAppWindow(&settings);
        surface.configureShellWindow(&bar, true, false);
        settings.show();
        bar.show();
        QCoreApplication::processEvents();
        const auto app = reinterpret_cast<HWND>(settings.winId());
        const auto rail = reinterpret_cast<HWND>(bar.winId());
        QVERIFY(bar.flags().testFlag(Qt::WindowDoesNotAcceptFocus));
        QVERIFY(GetWindowLongPtrW(rail, GWL_EXSTYLE) & WS_EX_NOACTIVATE);
        QVERIFY(GetPropW(app, L"Celestia.X1.ShellSettings") == app);

        SetActiveWindow(app);
        QCOMPARE(GetActiveWindow(), app);
        const auto policy = SendMessageW(rail, WM_MOUSEACTIVATE,
            reinterpret_cast<WPARAM>(rail), MAKELPARAM(HTCLIENT, WM_LBUTTONDOWN));
        QCOMPARE(policy, LRESULT(MA_NOACTIVATE));
        QCOMPARE(GetActiveWindow(), app);
        QVERIFY(ShowWindowAsync(app, SW_MINIMIZE));
        QTRY_VERIFY(IsIconic(app));
        QTRY_COMPARE(settings.windowState(), Qt::WindowMinimized);
        QVERIFY(PostMessageW(app, WM_SYSCOMMAND, SC_RESTORE, 0));
        QTRY_VERIFY(!IsIconic(app));
        QVERIFY(!(GetWindowLongPtrW(app, GWL_EXSTYLE) & WS_EX_TOPMOST));

        // Reply/keyboard promotion and native surface recreation must preserve the Qt policy.
        surface.configureShellWindow(&bar, false, false);
        QVERIFY(!bar.flags().testFlag(Qt::WindowDoesNotAcceptFocus));
        QVERIFY(!(GetWindowLongPtrW(reinterpret_cast<HWND>(bar.winId()), GWL_EXSTYLE) & WS_EX_NOACTIVATE));
        surface.configureShellWindow(&bar, true, false);
        surface.registerShellLayer(&bar, {}, "bar");
        bar.hide();
        bar.destroy();
        bar.show();
        QCoreApplication::processEvents();
        QCOMPARE(SendMessageW(reinterpret_cast<HWND>(bar.winId()), WM_MOUSEACTIVATE,
            static_cast<WPARAM>(bar.winId()), MAKELPARAM(HTCLIENT, WM_LBUTTONDOWN)), LRESULT(MA_NOACTIVATE));
        surface.focusShellWindow(&bar);
        QVERIFY(!bar.flags().testFlag(Qt::WindowDoesNotAcceptFocus));
        QVERIFY(!bar.property("_celestiaNoActivate").toBool());
    }

};

int main(int argc, char **argv) {
    // Never activate, minimize, or send synthetic pointer input on the user's desktop.
    const auto name = QStringLiteral("CelestiaSettingsTest-%1").arg(QUuid::createUuid().toString(QUuid::WithoutBraces));
    const auto original = GetThreadDesktop(GetCurrentThreadId());
    const auto desktop = CreateDesktopW(reinterpret_cast<LPCWSTR>(name.utf16()), nullptr, nullptr, 0,
        DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS, nullptr);
    if (!desktop || !SetThreadDesktop(desktop)) return 2;
    int result;
    {
        QGuiApplication app(argc, argv);
        app.setQuitOnLastWindowClosed(false);
        SettingsActivationTest test;
        result = QTest::qExec(&test, argc, argv);
    }
    SetThreadDesktop(original);
    CloseDesktop(desktop);
    return result;
}

#include "settings_activation_test.moc"
