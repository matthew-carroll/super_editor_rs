cmake_minimum_required(VERSION 3.24)
project(SuperEditorLinuxExample LANGUAGES C)

set(CMAKE_C_STANDARD 17)
set(CMAKE_C_STANDARD_REQUIRED ON)

find_package(PkgConfig REQUIRED)
pkg_check_modules(GTK4 REQUIRED IMPORTED_TARGET gtk4)

add_executable(super_editor_linux_example
    src/main.c
)

target_link_libraries(super_editor_linux_example PRIVATE PkgConfig::GTK4)
