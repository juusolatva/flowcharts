# Release package: the app, its Qt runtime and the frozen engine in one portable archive
# (ZIP on Windows, TGZ on Linux). Graphviz is not bundled; users install it themselves.
#
#   uv run --group packaging python desktop/packaging/freeze_engine.py
#   cmake -S desktop -B build/package -DCMAKE_BUILD_TYPE=Release \
#     -DFLOWCHARTS_PACKAGE=ON -DFLOWCHARTS_ENGINE_DIR=build/engine/flowcharts-engine
#   cmake --build build/package --config Release --parallel
#   cpack --config build/package/CPackConfig.cmake -C Release -B build/dist

if(Qt6_VERSION VERSION_LESS 6.5)
    message(FATAL_ERROR "Packaging needs Qt 6.5 or later for its deployment script")
endif()
if(NOT IS_DIRECTORY "${FLOWCHARTS_ENGINE_DIR}")
    message(FATAL_ERROR
        "FLOWCHARTS_ENGINE_DIR must name the frozen engine (desktop/packaging/freeze_engine.py)")
endif()
get_filename_component(FLOWCHARTS_ENGINE_DIR "${FLOWCHARTS_ENGINE_DIR}" ABSOLUTE)

# Windows users expect the program at the top of the unpacked folder.
if(WIN32)
    set(CMAKE_INSTALL_BINDIR ".") # shadows the GNUInstallDirs cache entry
endif()
include(GNUInstallDirs)

# Linux: load the packaged Qt libraries, not whichever Qt the system has.
if(NOT WIN32)
    set_target_properties(flowcharts-desktop PROPERTIES
        INSTALL_RPATH "$ORIGIN/../${CMAKE_INSTALL_LIBDIR}")
endif()
install(TARGETS flowcharts-desktop RUNTIME DESTINATION "${CMAKE_INSTALL_BINDIR}")
# The app looks for engine/flowcharts-engine beside its executable.
install(DIRECTORY "${FLOWCHARTS_ENGINE_DIR}/" DESTINATION "${CMAKE_INSTALL_BINDIR}/engine"
    USE_SOURCE_PERMISSIONS)
install(FILES
    "${PROJECT_SOURCE_DIR}/../LICENSE"
    "${CMAKE_CURRENT_LIST_DIR}/README.txt"
    "${CMAKE_CURRENT_LIST_DIR}/THIRD-PARTY-NOTICES.txt"
    DESTINATION .)
install(DIRECTORY "${CMAKE_CURRENT_LIST_DIR}/licenses" DESTINATION .)

set(deploy_options "")
if(WIN32)
    # Leave out Mesa's software OpenGL and Microsoft's shader compiler: Widgets draws without
    # them, and neither licence is in THIRD-PARTY-NOTICES.txt.
    set(deploy_options DEPLOY_TOOL_OPTIONS --no-opengl-sw --no-system-d3d-compiler)
endif()
qt_generate_deploy_app_script(
    TARGET flowcharts-desktop
    OUTPUT_SCRIPT deploy_script
    NO_TRANSLATIONS
    NO_COMPILER_RUNTIME
    ${deploy_options}
)
if(WIN32)
    # Qt took its default from CMAKE_INSTALL_BINDIR when find_package(Qt6) ran, before the
    # override above, and would put its DLLs in bin\ away from the program.
    install(CODE [[set(QT_DEPLOY_BIN_DIR ".")]])
endif()
install(SCRIPT "${deploy_script}")

# The MSVC runtime as plain DLLs beside the program, so nothing has to be installed.
if(MSVC)
    set(CMAKE_INSTALL_SYSTEM_RUNTIME_DESTINATION "${CMAKE_INSTALL_BINDIR}")
    include(InstallRequiredSystemLibraries)
endif()

if(WIN32)
    set(CPACK_GENERATOR ZIP)
    set(FLOWCHARTS_PLATFORM windows-x64)
else()
    set(CPACK_GENERATOR TGZ)
    set(FLOWCHARTS_PLATFORM linux-x86_64)
endif()
set(CPACK_PACKAGE_NAME flowcharts-desktop)
set(CPACK_PACKAGE_VENDOR flowcharts)
set(CPACK_PACKAGE_VERSION "${PROJECT_VERSION}")
set(CPACK_PACKAGE_FILE_NAME "flowcharts-desktop-${PROJECT_VERSION}-${FLOWCHARTS_PLATFORM}")
set(CPACK_INCLUDE_TOPLEVEL_DIRECTORY ON)
set(CPACK_STRIP_FILES ON)
include(CPack)
