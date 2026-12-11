# The Luau VM and its JNI bridge: for each Android ABI through the NDK, and
# for this computer, where the unit tests run it (`buildHostLuau`).
cmake_minimum_required(VERSION 3.22)
project(sheprd_luau CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)

# tools/vendor-luau.sh; third-party code, whose warnings are not ours to fix.
file(GLOB luau_sources CONFIGURE_DEPENDS
    luau/Ast/src/*.cpp
    luau/Bytecode/src/*.cpp
    luau/Common/src/*.cpp
    luau/Compiler/src/*.cpp
    luau/VM/src/*.cpp)
add_library(luau STATIC ${luau_sources})
target_include_directories(luau SYSTEM
    PUBLIC luau/Common/include luau/Compiler/include luau/VM/include
    PRIVATE luau/Ast/include luau/Bytecode/include luau/Compiler/src luau/VM/src)
target_compile_options(luau PRIVATE -w -ffunction-sections -fdata-sections)
# Only the interpreter is worth its size: the rest runs once per component.
set_source_files_properties(${luau_sources} PROPERTIES COMPILE_OPTIONS -Os)
file(GLOB luau_vm CONFIGURE_DEPENDS luau/VM/src/*.cpp)
set_source_files_properties(${luau_vm} PROPERTIES COMPILE_OPTIONS -O2)

add_library(sheprd_luau SHARED component.cpp jni.cpp)
target_compile_options(sheprd_luau PRIVATE -Wall -Wextra -Werror)
target_link_libraries(sheprd_luau PRIVATE luau)
if(ANDROID)
    target_link_options(sheprd_luau PRIVATE -Wl,--gc-sections -Wl,--exclude-libs,ALL -Wl,--icf=all)
else()
    find_package(JNI REQUIRED COMPONENTS JVM)
    target_include_directories(sheprd_luau PRIVATE ${JNI_INCLUDE_DIRS})
endif()
