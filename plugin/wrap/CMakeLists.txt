# Prismo's plugins as CLAP, VST3 and (on a Mac) AUv2, through clap-wrapper.
#
#     cmake -S wrap -B build/wrap -DCMAKE_BUILD_TYPE=Release
#     cmake --build build/wrap --config Release
#
# (or `make wrapped` from plugin/). The plugin is the same code the Makefile builds, compiled
# into a static library; clap-wrapper puts each format's front door on it. It fetches
# clap-wrapper and the VST3 SDK the first time (set VST3_SDK_ROOT to use a copy you have).
cmake_minimum_required(VERSION 3.21)

if(APPLE)
  set(CMAKE_OSX_DEPLOYMENT_TARGET 10.13 CACHE STRING "")
  set(CMAKE_OSX_ARCHITECTURES "arm64;x86_64" CACHE STRING "")
endif()

project(prismo-plugins VERSION 0.3.0 LANGUAGES C CXX)
set(CMAKE_C_STANDARD 11)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_C_VISIBILITY_PRESET hidden)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)

get_filename_component(PLUGIN_DIR "${CMAKE_CURRENT_SOURCE_DIR}/.." ABSOLUTE)
get_filename_component(REPO "${PLUGIN_DIR}/.." ABSOLUTE)
set(ENGINE "${REPO}/engine")
set(SAMPLER "${REPO}/sampler")
set(KIT "${REPO}/kit")

# ---- the factory content, carried inside the plugin ----
add_executable(prismo-embed "${PLUGIN_DIR}/tools/embed.c")
file(GLOB TABLES CONFIGURE_DEPENDS "${ENGINE}/wavetables/*.wav")
file(GLOB PATCHES CONFIGURE_DEPENDS "${ENGINE}/presets/*.json")
file(GLOB KITS CONFIGURE_DEPENDS "${PLUGIN_DIR}/kits/*.json")
file(GLOB FONTS CONFIGURE_DEPENDS "${PLUGIN_DIR}/third_party/fonts/*.ttf")
set(GEN "${CMAKE_CURRENT_BINARY_DIR}/gen")
add_custom_command(
  OUTPUT "${GEN}/tables.c" "${GEN}/patches.c" "${GEN}/kits.c" "${GEN}/fonts.c"
  COMMAND ${CMAKE_COMMAND} -E make_directory "${GEN}"
  COMMAND prismo-embed "${GEN}/tables.c" pu_factory_tables ${TABLES}
  COMMAND prismo-embed "${GEN}/patches.c" pu_factory_patches ${PATCHES}
  COMMAND prismo-embed "${GEN}/kits.c" pu_factory_kits ${KITS}
  COMMAND prismo-embed "${GEN}/fonts.c" pu_fonts ${FONTS}
  DEPENDS prismo-embed ${TABLES} ${PATCHES} ${KITS} ${FONTS}
  VERBATIM)

# ---- the engines ----
file(GLOB_RECURSE ENGINE_SRC CONFIGURE_DEPENDS "${ENGINE}/src/*.c")
file(GLOB SAMPLER_SRC CONFIGURE_DEPENDS "${SAMPLER}/src/*.c")
file(GLOB KIT_SRC CONFIGURE_DEPENDS "${KIT}/src/*.c")
add_library(prismo-engines OBJECT ${ENGINE_SRC} ${SAMPLER_SRC} ${KIT_SRC})
target_include_directories(prismo-engines PRIVATE "${ENGINE}/include" "${SAMPLER}/include" "${KIT}/include")
set_source_files_properties(${ENGINE_SRC} PROPERTIES INCLUDE_DIRECTORIES "${ENGINE}/src")
set_source_files_properties(${SAMPLER_SRC} PROPERTIES INCLUDE_DIRECTORIES "${SAMPLER}/src")
set_source_files_properties(${KIT_SRC} PROPERTIES INCLUDE_DIRECTORIES "${KIT}/src")

# ---- the plugin, as a static library (everything but clap_entry) ----
file(GLOB_RECURSE PLUGIN_SRC CONFIGURE_DEPENDS "${PLUGIN_DIR}/src/*.c")
list(REMOVE_ITEM PLUGIN_SRC "${PLUGIN_DIR}/src/clap_entry.c")
list(FILTER PLUGIN_SRC EXCLUDE REGEX "window_")
if(APPLE)
  enable_language(OBJC)
  list(APPEND PLUGIN_SRC "${PLUGIN_DIR}/src/gui/window_cocoa.m")
  set_source_files_properties("${PLUGIN_DIR}/src/gui/window_cocoa.m" PROPERTIES COMPILE_FLAGS "-fno-objc-arc")
elseif(WIN32)
  list(APPEND PLUGIN_SRC "${PLUGIN_DIR}/src/gui/window_win32.c")
else()
  list(APPEND PLUGIN_SRC "${PLUGIN_DIR}/src/gui/window_x11.c")
endif()
add_library(prismo-impl STATIC ${PLUGIN_SRC} "${GEN}/tables.c" "${GEN}/patches.c" "${GEN}/kits.c" "${GEN}/fonts.c"
            $<TARGET_OBJECTS:prismo-engines>)
target_include_directories(prismo-impl PUBLIC "${PLUGIN_DIR}/third_party/clap/include" "${PLUGIN_DIR}/src"
                           PRIVATE "${ENGINE}/include" "${SAMPLER}/include" "${KIT}/include")
if(NOT MSVC)
  target_compile_options(prismo-engines PRIVATE -fno-math-errno -fno-trapping-math -w)
  target_compile_options(prismo-impl PRIVATE $<$<COMPILE_LANGUAGE:C>:-fno-math-errno -fno-trapping-math -Wall -Wextra -Wno-unused-parameter>)
endif()
find_package(Threads REQUIRED)
target_link_libraries(prismo-impl PUBLIC Threads::Threads)
if(APPLE)
  target_link_libraries(prismo-impl PUBLIC "-framework Cocoa")
elseif(WIN32)
  target_link_libraries(prismo-impl PUBLIC user32 gdi32 comdlg32)
else()
  find_package(X11 REQUIRED)
  target_link_libraries(prismo-impl PUBLIC X11::X11)
endif()
if(NOT WIN32)
  target_link_libraries(prismo-impl PUBLIC m)
endif()

# ---- clap-wrapper ----
include(FetchContent)
FetchContent_Declare(clap-wrapper
  GIT_REPOSITORY https://github.com/free-audio/clap-wrapper.git
  GIT_TAG c3a2531a5e66572b4246fc64271e2103d0de37bb)  # main, 2026-11-19 (make_clapfirst_plugins is newer than the last tag)
set(CLAP_WRAPPER_DOWNLOAD_DEPENDENCIES TRUE CACHE BOOL "")
set(CLAP_WRAPPER_DONT_ADD_TARGETS TRUE CACHE BOOL "")
FetchContent_MakeAvailable(clap-wrapper)

set(FORMATS CLAP VST3)
if(APPLE)
  list(APPEND FORMATS AUV2)
endif()

make_clapfirst_plugins(
  TARGET_NAME prismo
  IMPL_TARGET prismo-impl
  OUTPUT_NAME "Prismo"
  ENTRY_SOURCE "${PLUGIN_DIR}/src/clap_entry.c"
  BUNDLE_IDENTIFIER "tech.normalvector.prismo"
  BUNDLE_VERSION "${PROJECT_VERSION}"
  ASSET_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/out"
  # the AU codes (aumu Prsm, PKit and PSmp, by NmVc) come from the plugin's own factory info
  COPY_AFTER_BUILD FALSE
  PLUGIN_FORMATS ${FORMATS})
