cmake_minimum_required(VERSION 3.21)
project(CelestiaX1UI VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.8 REQUIRED COMPONENTS Core Gui Qml Quick QuickControls2 ShaderTools Concurrent)

qt_standard_project_setup(REQUIRES 6.8)

find_program(WINDRES_EXECUTABLE NAMES windres HINTS "E:/Dev/Qt/Tools/mingw1310_64/bin")
set(CELESTIA_ICON_OBJ "${CMAKE_CURRENT_BINARY_DIR}/celestia_icon.o")
if(WINDRES_EXECUTABLE AND EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/../assets/celestia.ico")
    add_custom_command(
        OUTPUT "${CELESTIA_ICON_OBJ}"
        COMMAND "${WINDRES_EXECUTABLE}" -i celestia.rc -o "${CELESTIA_ICON_OBJ}" -O coff -F pe-x86-64
        WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/../assets"
        DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/../assets/celestia.rc" "${CMAKE_CURRENT_SOURCE_DIR}/../assets/celestia.ico"
        COMMENT "Compiling Windows app icon resource (celestia.ico)"
    )
    set(CELESTIA_UI_ICON_SRC "${CELESTIA_ICON_OBJ}")
else()
    set(CELESTIA_UI_ICON_SRC "")
endif()

qt_add_library(celestia_ui SHARED
    src/main.cpp
    src/app_icon_provider.hpp
    src/app_icon_provider.cpp
    src/ipc_client.hpp
    src/ipc_client.cpp
    src/win_surface.hpp
    src/taskbar_target_identity.hpp
    src/win_surface.cpp
    ${CELESTIA_UI_ICON_SRC}
)

set_source_files_properties(qml/theme/Theme.qml qml/theme/SettingsFonts.qml PROPERTIES
    QT_QML_SINGLETON_TYPE TRUE
)

target_include_directories(celestia_ui PRIVATE src)

qt_add_qml_module(celestia_ui
    URI CelestiaUI
    VERSION 1.0
    NO_PLUGIN
    QML_FILES
        qml/Main.qml
        qml/theme/Theme.qml
        qml/theme/SettingsFonts.qml
        qml/components/SettingsText.qml
        qml/components/SettingsTypographyView.qml
        qml/components/Anim.qml
        qml/components/FluentIcon.qml
        qml/components/BrightnessIcon.qml
        qml/components/FluentSlider.qml
        qml/components/FluentScrollRail.qml
        qml/components/WeatherIcon.qml
        qml/components/MediaGlyph.qml
        qml/components/AudioVisualizerCanvas.qml
        qml/components/RoundedImage.qml
        qml/components/StyledRect.qml
        qml/components/RoundedSurface.qml
        qml/components/SurfaceLayout.js
        qml/components/Bluetooth.js
        qml/components/BatteryGlyph.js
        qml/components/ScrollingTitle.qml
        qml/components/PresentationSettingsView.qml
        qml/components/X1WidgetVisual.qml
        qml/components/X1MediaEditor.qml
        qml/components/ClockCalendarView.qml
        qml/components/ControlCenterView.qml
        qml/components/NotificationsView.qml
        qml/components/PowerMenuView.qml
        qml/components/DesktopMenuView.qml
        qml/components/BarMenuView.qml
        qml/components/TaskMenuView.qml
        qml/components/WidgetsManagerView.qml
        qml/components/DesktopStylePicker.qml
        qml/components/FlipTile.qml
        qml/components/SettingsView.qml
        qml/components/WeatherView.qml
        qml/components/CryptoView.qml
        qml/components/DiskView.qml
        qml/components/TrafficView.qml
        qml/components/TrafficFormat.js
        qml/components/InternetUsageView.qml
        qml/components/WallpaperView.qml
        qml/components/TrayMenuView.qml
        qml/modules/ScreenFrameWindow.qml
        qml/modules/LeftBarWindow.qml
        qml/modules/LeftPopoutWindow.qml
        qml/modules/TaskbarPeekWindow.qml
        qml/modules/DesktopWidgetWindow.qml
        qml/modules/TopDrawerWindow.qml
        qml/modules/BottomLauncherWindow.qml
        qml/modules/LaunchpadWindow.qml
        qml/modules/WallpaperTransitionWindow.qml
        qml/modules/TopRightNotifWindow.qml
        qml/modules/OsdWindow.qml
        qml/modules/TopLyricsWindow.qml
        qml/modules/SettingsWindow.qml
)

qt_add_shaders(celestia_ui "celestia_shaders"
    PREFIX "/CelestiaUI/shaders"
    BASE "shaders"
    FILES
        shaders/caelestia_frame.frag
        shaders/surface_mask.frag
        shaders/surface_fill.frag
        shaders/rounded_image.frag
        shaders/x1_crop_image.frag
        shaders/wallpaper_transition.frag
)

set_target_properties(celestia_ui PROPERTIES
    PREFIX ""
    OUTPUT_NAME "celestia_ui"
)

if(MINGW)
    target_link_options(celestia_ui PRIVATE $<$<CONFIG:Release>:-s>)
    # SettingsView.qml generates a very large qmlcache C++ unit; the default COFF
    # object format runs out of sections, so use the extended big-obj format.
    target_compile_options(celestia_ui PRIVATE -Wa,-mbig-obj)
endif()

target_link_libraries(celestia_ui PRIVATE
    Qt6::Core
    Qt6::Concurrent
    wlanapi
    Qt6::Gui
    Qt6::Qml
    Qt6::Quick
    Qt6::QuickControls2
    user32
    shell32
    ole32
    gdi32
    uuid
    dwmapi
    comdlg32
    psapi
)
