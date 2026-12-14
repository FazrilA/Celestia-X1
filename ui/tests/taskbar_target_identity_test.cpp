#include "../src/taskbar_target_identity.hpp"

#include <cstdio>
#include <iterator>
#include <string>
#include <stdexcept>
#include <utility>
#include <vector>

namespace {
constexpr wchar_t kFixtureWindowClass[] = L"CelestiaTaskbarIdentityFixture";
constexpr wchar_t kFixtureWindowTitle[] = L"Celestia disposable taskbar identity fixture";

LRESULT CALLBACK fixtureWindowProc(HWND window, UINT message, WPARAM wParam, LPARAM lParam) {
    if (message == WM_CLOSE) {
        DestroyWindow(window);
        return 0;
    }
    if (message == WM_DESTROY) {
        return 0;
    }
    return DefWindowProcW(window, message, wParam, lParam);
}

bool createFixtureWindow() {
    WNDCLASSW wc{};
    wc.lpfnWndProc = fixtureWindowProc;
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpszClassName = kFixtureWindowClass;
    if (!RegisterClassW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
        return false;
    }
    HWND window = CreateWindowExW(
        0, kFixtureWindowClass, kFixtureWindowTitle, WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, 320, 180, nullptr, nullptr, wc.hInstance, nullptr
    );
    if (!window) {
        return false;
    }
    MSG message{};
    while (GetMessageW(&message, nullptr, 0, 0) > 0) {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    return true;
}

struct WindowSearch {
    DWORD pid{};
    HWND result{};
};

void ensure(bool condition, const char *message) {
    if (!condition) {
        throw std::runtime_error(message);
    }
}

struct FixtureProcess {
    PROCESS_INFORMATION process{};
    HWND window{};

    FixtureProcess() = default;
    FixtureProcess(const FixtureProcess &) = delete;
    FixtureProcess &operator=(const FixtureProcess &) = delete;

    FixtureProcess(FixtureProcess &&other) noexcept : process(other.process), window(other.window) {
        other.process = {};
        other.window = nullptr;
    }

    ~FixtureProcess() {
        if (!process.hProcess) {
            return;
        }
        if (WaitForSingleObject(process.hProcess, 0) != WAIT_OBJECT_0) {
            if (window && IsWindow(window)) {
                PostMessageW(window, WM_CLOSE, 0, 0);
            }
            PostThreadMessageW(process.dwThreadId, WM_QUIT, 0, 0);
            if (WaitForSingleObject(process.hProcess, 3000) != WAIT_OBJECT_0) {
                TerminateProcess(process.hProcess, 0xCE1);
                WaitForSingleObject(process.hProcess, 3000);
            }
        }
        if (process.hThread) {
            CloseHandle(process.hThread);
        }
        CloseHandle(process.hProcess);
    }
};

HWND waitForFixtureWindow(DWORD pid);

FixtureProcess launchFixtureProcess() {
    wchar_t executablePath[32768]{};
    const DWORD executableLength = GetModuleFileNameW(
        nullptr, executablePath, static_cast<DWORD>(std::size(executablePath)));
    ensure(executableLength > 0 && executableLength < std::size(executablePath),
           "could not resolve the fixture executable path");

    const std::wstring command = L"\"" + std::wstring(executablePath, executableLength) + L"\" --fixture";
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    FixtureProcess fixture;
    std::vector<wchar_t> mutableCommand(command.begin(), command.end());
    mutableCommand.push_back(L'\0');
    ensure(CreateProcessW(nullptr, mutableCommand.data(), nullptr, nullptr, FALSE, CREATE_NEW_PROCESS_GROUP,
                          nullptr, nullptr, &startup, &fixture.process) != FALSE,
           "could not start the disposable fixture process");

    fixture.window = waitForFixtureWindow(fixture.process.dwProcessId);
    ensure(fixture.window != nullptr, "fixture process did not create its test window");
    return fixture;
}

BOOL CALLBACK findFixtureWindow(HWND window, LPARAM data) {
    auto *search = reinterpret_cast<WindowSearch *>(data);
    DWORD pid = 0;
    GetWindowThreadProcessId(window, &pid);
    if (pid != search->pid) {
        return TRUE;
    }
    wchar_t title[256]{};
    if (GetWindowTextW(window, title, static_cast<int>(std::size(title))) > 0
        && std::wstring(title) == kFixtureWindowTitle) {
        search->result = window;
        return FALSE;
    }
    return TRUE;
}

HWND waitForFixtureWindow(DWORD pid) {
    for (int attempt = 0; attempt < 100; ++attempt) {
        WindowSearch search{pid, nullptr};
        EnumWindows(findFixtureWindow, reinterpret_cast<LPARAM>(&search));
        if (search.result) {
            return search.result;
        }
        Sleep(20);
    }
    return nullptr;
}

bool queryFixtureIdentity(HANDLE process, std::wstring &imagePath, ULONGLONG &creationTime) {
    FILETIME created{}, exited{}, kernel{}, user{};
    if (!GetProcessTimes(process, &created, &exited, &kernel, &user)) {
        return false;
    }
    creationTime = (static_cast<ULONGLONG>(created.dwHighDateTime) << 32) | created.dwLowDateTime;
    std::vector<wchar_t> path(32768);
    DWORD length = static_cast<DWORD>(path.size());
    if (!QueryFullProcessImageNameW(process, 0, path.data(), &length)) {
        return false;
    }
    imagePath.assign(path.data(), length);
    return true;
}

int runFixtureChild() {
    return createFixtureWindow() ? 0 : 2;
}

void testFixtureProcessIdentity() {
    FixtureProcess fixture = launchFixtureProcess();
    std::wstring imagePath;
    ULONGLONG creationTime = 0;
    ensure(queryFixtureIdentity(fixture.process.hProcess, imagePath, creationTime),
           "could not read disposable fixture identity");

    HANDLE validated = nullptr;
    ensure(openValidatedTaskbarTarget(fixture.window, fixture.process.dwProcessId,
                                      imagePath, creationTime, 0, &validated),
           "matching window and process identity was rejected");
    CloseHandle(validated);

    ensure(!openValidatedTaskbarTarget(fixture.window, GetCurrentProcessId(), imagePath,
                                       creationTime, 0, &validated),
           "a mismatched PID was accepted");
    ensure(!openValidatedTaskbarTarget(GetDesktopWindow(), fixture.process.dwProcessId, imagePath,
                                       creationTime, 0, &validated),
           "a mismatched HWND was accepted");
    ensure(!openValidatedTaskbarTarget(fixture.window, fixture.process.dwProcessId,
                                       L"C:\\not-the-fixture.exe", creationTime, 0, &validated),
           "a mismatched image path was accepted");
    ensure(!openValidatedTaskbarTarget(fixture.window, fixture.process.dwProcessId,
                                       imagePath, creationTime + 1, 0, &validated),
           "a mismatched process creation time was accepted");

    SendMessageW(fixture.window, WM_CLOSE, 0, 0);
    ensure(!IsWindow(fixture.window), "fixture window remained after Close");
    ensure(WaitForSingleObject(fixture.process.hProcess, 0) == WAIT_TIMEOUT,
           "fixture process exited when only the window closed");
    ensure(!openValidatedTaskbarTarget(fixture.window, fixture.process.dwProcessId,
                                       imagePath, creationTime, 0, &validated),
           "a closed window was accepted while its process remained alive");
    PostThreadMessageW(fixture.process.dwThreadId, WM_QUIT, 0, 0);
    ensure(WaitForSingleObject(fixture.process.hProcess, 5000) == WAIT_OBJECT_0,
           "fixture did not exit after the test signaled its message loop");
    ensure(!openValidatedTaskbarTarget(fixture.window, fixture.process.dwProcessId,
                                       imagePath, creationTime, 0, &validated),
           "a closed fixture process was accepted");
}

void testEndTaskHandleOnlyTargetsFixture() {
    FixtureProcess fixture = launchFixtureProcess();
    std::wstring imagePath;
    ULONGLONG creationTime = 0;
    ensure(queryFixtureIdentity(fixture.process.hProcess, imagePath, creationTime),
           "could not read disposable fixture identity");
    HANDLE validated = nullptr;
    ensure(openValidatedTaskbarTarget(fixture.window, fixture.process.dwProcessId,
                                     imagePath, creationTime, PROCESS_TERMINATE, &validated),
           "could not open the validated disposable fixture for End Task");
    const BOOL terminated = TerminateProcess(validated, 0xCE2);
    CloseHandle(validated);
    ensure(terminated != FALSE, "could not terminate the disposable fixture process");
    ensure(WaitForSingleObject(fixture.process.hProcess, 5000) == WAIT_OBJECT_0,
           "disposable fixture process did not terminate");
}
} // namespace

int wmain(int argc, wchar_t **argv) {
    if (argc > 1 && std::wstring(argv[1]) == L"--fixture") {
        return runFixtureChild();
    }
    try {
        testFixtureProcessIdentity();
        testEndTaskHandleOnlyTargetsFixture();
        return 0;
    } catch (const std::exception &error) {
        std::fprintf(stderr, "%s\n", error.what());
        return 1;
    }
}
