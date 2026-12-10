cmake_minimum_required(VERSION 3.21)
project(FlowchartsDesktop VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_AUTOMOC ON)
option(FLOWCHARTS_COVERAGE "Instrument native tests for GCC coverage reports" OFF)
option(FLOWCHARTS_PACKAGE "Install rules and a portable archive with the frozen engine" OFF)
set(FLOWCHARTS_ENGINE_DIR "" CACHE PATH "Frozen engine directory for FLOWCHARTS_PACKAGE")
if(FLOWCHARTS_COVERAGE)
    if(NOT CMAKE_CXX_COMPILER_ID STREQUAL "GNU")
        message(FATAL_ERROR "Native coverage currently requires GCC/gcov")
    endif()
    add_compile_options(--coverage -O0 -g)
    add_link_options(--coverage)
endif()
if(MSVC)
    add_compile_options(/utf-8)
endif()

find_package(Qt6 6.4 REQUIRED COMPONENTS Widgets)
include(CTest)

add_library(flowcharts-ui STATIC
    src/chartsettings.cpp src/chartsettings.h
    src/commandline.cpp src/commandline.h
    src/protocol.cpp src/protocol.h
    src/engineclient.cpp src/engineclient.h
    src/chartref.h src/history.h
    src/callindex.cpp src/callindex.h
    src/workspace.cpp src/workspace_calls.cpp src/workspace.h
    src/drawing.cpp src/drawing.h
    src/graphlayout.cpp src/graphlayout.h
    src/graphview.cpp src/graphview.h
    src/sourceview.cpp src/sourceview.h
    src/charttree.cpp src/charttree.h
    src/chartbrowser.cpp src/chartbrowser.h
    src/callspanel.cpp src/callspanel.h
    src/mainwindow.cpp src/mainwindow.h src/mainwindow_data.cpp
)
target_include_directories(flowcharts-ui PUBLIC src)
target_link_libraries(flowcharts-ui PUBLIC Qt6::Widgets)
if(MSVC)
    target_compile_options(flowcharts-ui PRIVATE /W4)
else()
    target_compile_options(flowcharts-ui PRIVATE -Wall -Wextra -Wpedantic)
endif()

qt_add_executable(flowcharts-desktop WIN32 src/main.cpp)
target_link_libraries(flowcharts-desktop PRIVATE flowcharts-ui)
# Development launcher, used when no bundled engine sits beside the executable.
get_filename_component(FLOWCHARTS_PROJECT_DIR "${CMAKE_CURRENT_SOURCE_DIR}/.." ABSOLUTE)
target_compile_definitions(flowcharts-desktop PRIVATE
    FLOWCHARTS_PROJECT_DIR="${FLOWCHARTS_PROJECT_DIR}"
    FLOWCHARTS_VERSION="${PROJECT_VERSION}")

if(FLOWCHARTS_PACKAGE)
    include(packaging/package.cmake)
endif()

if(BUILD_TESTING)
    find_package(Qt6 6.4 REQUIRED COMPONENTS Test)
    foreach(test_name IN ITEMS
            commandline protocol history workspace workspacecalls drawing graphlayout widgets chartbrowser chartsearch engineclient
            mainwindow mainwindowgraph)
        qt_add_executable(test-${test_name} tests/test_${test_name}.cpp)
        target_link_libraries(test-${test_name} PRIVATE flowcharts-ui Qt6::Test)
        set_target_properties(test-${test_name} PROPERTIES WIN32_EXECUTABLE FALSE)
        add_test(NAME desktop-${test_name} COMMAND test-${test_name}
            -o test-${test_name}.txt,txt -o -,txt)
        set_tests_properties(desktop-${test_name} PROPERTIES
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen" TIMEOUT 30)
    endforeach()
    qt_add_executable(test-integration tests/test_integration.cpp)
    target_link_libraries(test-integration PRIVATE flowcharts-ui Qt6::Test)
    target_compile_definitions(test-integration PRIVATE
        FLOWCHARTS_PROJECT_DIR="${FLOWCHARTS_PROJECT_DIR}")
    set_target_properties(test-integration PROPERTIES WIN32_EXECUTABLE FALSE)
    add_test(NAME desktop-integration COMMAND test-integration
        -o test-integration.txt,txt -o -,txt)
    set_tests_properties(desktop-integration PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen" TIMEOUT 60)
    qt_add_executable(fake-engine tests/fake_engine.cpp)
    target_link_libraries(fake-engine PRIVATE Qt6::Core)
    set_target_properties(fake-engine PROPERTIES WIN32_EXECUTABLE FALSE)
    add_dependencies(test-engineclient fake-engine)
    add_dependencies(test-mainwindow fake-engine)
    add_dependencies(test-mainwindowgraph fake-engine)
    add_dependencies(test-commandline flowcharts-desktop)
endif()
