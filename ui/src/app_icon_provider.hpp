#pragma once

#include <QQuickImageProvider>
#include <QCache>
#include <QImage>
#include <QMutex>
#include <QString>

/// Native Win32 App Icon Provider (`image://appicon/<percent_encoded_path>`).
/// Extracts crisp Windows 11 icons from `.lnk`, `.exe`, `.url`, and System32 tools via
/// `SHGetFileInfoW` + `QImage::fromHICON`, with an in-memory cache for 0ms repeat lookups.
class AppIconProvider : public QQuickImageProvider {
public:
    AppIconProvider();
    QImage requestImage(const QString &id, QSize *size, const QSize &requestedSize) override;

private:
    QMutex m_mutex;
    QCache<QString, QImage> m_cache{16 * 1024 * 1024};
};
