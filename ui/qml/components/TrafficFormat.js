.pragma library

function rate(kbps) {
    if (kbps >= 1024) return (kbps / 1024.0).toFixed(2) + " MB/s"
    return kbps.toFixed(kbps >= 100 ? 0 : 1) + " KB/s"
}
