cmake_minimum_required(VERSION 3.21)
project(vicerpf_mods CXX C)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded")  # no VC++ redist needed
add_compile_definitions(NOMINMAX WIN32_LEAN_AND_MEAN)
include(FetchContent)
FetchContent_Declare(minhook GIT_REPOSITORY https://github.com/TsudaKageyu/minhook.git GIT_TAG v1.3.3)
FetchContent_GetProperties(minhook)
if(NOT minhook_POPULATED)
  FetchContent_Populate(minhook)  # v1.3.3 has no CMake build of its own
endif()
add_library(minhook STATIC ${minhook_SOURCE_DIR}/src/buffer.c ${minhook_SOURCE_DIR}/src/hook.c
  ${minhook_SOURCE_DIR}/src/trampoline.c ${minhook_SOURCE_DIR}/src/hde/hde64.c)
target_include_directories(minhook PUBLIC ${minhook_SOURCE_DIR}/include)
add_library(vicerpf_mods SHARED vicerpf_mods.cpp)
target_link_libraries(vicerpf_mods PRIVATE minhook)
if(MSVC)
  target_compile_options(vicerpf_mods PRIVATE /W4 /EHsc)
else()
  target_compile_options(vicerpf_mods PRIVATE -Wall -Wextra)
endif()

# A check without the game: build/Release/harness.exe build/Release (see test/harness.cpp)
add_library(fakegame SHARED test/fakegame.cpp)
set_target_properties(fakegame PROPERTIES OUTPUT_NAME "victory-image-test")
# the same stand-in under the names larp and darner give the title (harness.exe <folder> larp-image-test.dll)
add_custom_command(TARGET fakegame POST_BUILD
  COMMAND ${CMAKE_COMMAND} -E copy $<TARGET_FILE:fakegame> $<TARGET_FILE_DIR:fakegame>/larp-image-test.dll
  COMMAND ${CMAKE_COMMAND} -E copy $<TARGET_FILE:fakegame> $<TARGET_FILE_DIR:fakegame>/darner-image-test.dll)
add_executable(harness test/harness.cpp)
