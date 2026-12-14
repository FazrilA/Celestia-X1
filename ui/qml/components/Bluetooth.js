.pragma library

function battery(device) {
    const n = device.battery_percent
    return device.connected && Number.isInteger(n) && n >= 0 && n <= 100 ? n + "%" : ""
}

function nearby(device) {
    return device.remembered === false && device.connected === false
}

function tooltip(device) {
    return device.name + "\n" + (battery(device) || "Battery unavailable")
}

function status(device) {
    const kind = device.kind || "device"
    const state = device.connected == null ? "Status unavailable"
                : device.connected ? "Connected" : (nearby(device) ? "Available to pair" : "Paired")
    return state + " \u2022 " + kind[0].toUpperCase() + kind.slice(1)
}
