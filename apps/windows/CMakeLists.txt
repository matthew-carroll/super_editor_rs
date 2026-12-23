cmake_minimum_required(VERSION 3.24)
project(SuperEditorWindowsExample LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

add_executable(super_editor_windows_example WIN32
    src/main.cpp
)

target_compile_definitions(super_editor_windows_example PRIVATE
    UNICODE
    _UNICODE
    WIN32_LEAN_AND_MEAN
)
