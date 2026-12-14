cmake_minimum_required(VERSION 3.21)
project(CelestiaUiTests LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_AUTOMOC ON)
find_package(Qt6 6.8 REQUIRED COMPONENTS Quick QuickControls2 Test Concurrent)

# Build ui/ first. Load its registered QML types without starting the shell or IPC worker.
set(UI_DLL "${CMAKE_CURRENT_SOURCE_DIR}/../build/celestia_ui.dll" CACHE FILEPATH "Built UI library")
add_executable(surface_test surface_test.cpp ../src/win_surface.cpp ../src/ipc_client.cpp ../src/app_icon_provider.cpp)
target_include_directories(surface_test PRIVATE ../src)
target_compile_definitions(surface_test PRIVATE UI_DLL="${UI_DLL}")
target_link_libraries(surface_test PRIVATE Qt6::Quick Qt6::QuickControls2 Qt6::Test
    Qt6::Concurrent wlanapi
    user32 shell32 ole32 gdi32 uuid dwmapi comdlg32 psapi)
enable_testing()
add_test(NAME surface_test COMMAND surface_test)
