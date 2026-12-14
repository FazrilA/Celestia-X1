#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>

#include <string>
#include <vector>

// Opens only the process currently owning the supplied window, and only when its
// PID, image path, and creation time still match the snapshot shown by the UI.
inline bool openValidatedTaskbarTarget(
    HWND window,
    DWORD expectedPid,
    const std::wstring &expectedImagePath,
    ULONGLONG expectedCreationTime,
    DWORD additionalAccess,
    HANDLE *processOut
) {
    if (processOut) {
        *processOut = nullptr;
    }
    if (!processOut || !window || expectedPid == 0 || expectedImagePath.empty() || expectedCreationTime == 0) {
        return false;
    }

    DWORD windowPid = 0;
    if (!IsWindow(window) || GetWindowThreadProcessId(window, &windowPid) == 0 || windowPid != expectedPid) {
        return false;
    }

    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | additionalAccess, FALSE, expectedPid);
    if (!process) {
        return false;
    }

    FILETIME created{}, exited{}, kernel{}, user{};
    std::vector<wchar_t> imagePath(32768);
    DWORD imagePathLength = static_cast<DWORD>(imagePath.size());
    const bool factsRead = GetProcessTimes(process, &created, &exited, &kernel, &user)
        && QueryFullProcessImageNameW(process, 0, imagePath.data(), &imagePathLength);
    const ULONGLONG observedCreationTime =
        (static_cast<ULONGLONG>(created.dwHighDateTime) << 32) | created.dwLowDateTime;
    const bool sameImage = factsRead
        && imagePathLength == expectedImagePath.size()
        && CompareStringOrdinal(
               imagePath.data(), static_cast<int>(imagePathLength),
               expectedImagePath.data(), static_cast<int>(expectedImagePath.size()), TRUE
           ) == CSTR_EQUAL;

    windowPid = 0;
    const bool sameWindow = IsWindow(window)
        && GetWindowThreadProcessId(window, &windowPid) != 0
        && windowPid == expectedPid;
    if (!factsRead || observedCreationTime != expectedCreationTime || !sameImage || !sameWindow) {
        CloseHandle(process);
        return false;
    }

    *processOut = process;
    return true;
}
