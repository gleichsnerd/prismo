cmake_minimum_required(VERSION 3.16)
project(prismo-engine VERSION 1.0.0 LANGUAGES C)

option(PRISMO_BUILD_EXAMPLES "Build the examples" ON)
option(PRISMO_BUILD_TESTS "Build the tests" ON)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_C_VISIBILITY_PRESET hidden)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
find_package(Threads REQUIRED)

set(PRISMO_ENGINE_SOURCES
  src/data/load.c
  src/data/tables.c
  src/data/zones.c
  src/engine.c
  src/filter.c
  src/fx/chorus.c
  src/fx/compressor.c
  src/fx/convolve.c
  src/fx/delay.c
  src/fx/dimension.c
  src/fx/distortion.c
  src/fx/eq.c
  src/fx/filter.c
  src/fx/freq_shift.c
  src/fx/fx.c
  src/fx/hall.c
  src/fx/multiband.c
  src/fx/phaser.c
  src/fx/reverb.c
  src/fx/utility.c
  src/modulation.c
  src/osc/granular.c
  src/osc/render.c
  src/osc/setup.c
  src/osc/spectral.c
  src/params.c
  src/prismo_engine.c
  src/process.c
  src/voice.c
  src/workers.c
)
add_library(prismo_engine ${PRISMO_ENGINE_SOURCES})
target_include_directories(prismo_engine
  PUBLIC $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include> $<INSTALL_INTERFACE:include>
  PRIVATE src src/pocketry)
target_compile_definitions(prismo_engine PRIVATE pk_module_entry=prismo__module_entry PK_EXPORT=)
if(BUILD_SHARED_LIBS)
  target_compile_definitions(prismo_engine PRIVATE PRISMO_SHARED)
endif()
if(CMAKE_C_COMPILER_ID MATCHES "GNU|Clang")
  target_compile_options(prismo_engine PRIVATE -fno-math-errno -fno-trapping-math -Wall -Wextra -Wno-unused-parameter)
endif()
if(NOT WIN32)
  target_link_libraries(prismo_engine PRIVATE m)
endif()
target_link_libraries(prismo_engine PRIVATE Threads::Threads)

if(PRISMO_BUILD_EXAMPLES)
  add_executable(render_chord examples/render_chord.c)
  target_link_libraries(render_chord PRIVATE prismo_engine)
endif()

if(PRISMO_BUILD_TESTS)
  enable_testing()
  add_executable(test_prismo_engine tests/test_prismo_engine.c)
  target_link_libraries(test_prismo_engine PRIVATE prismo_engine)
  if(NOT WIN32)
    target_link_libraries(test_prismo_engine PRIVATE m)
  endif()
  add_test(NAME prismo_engine COMMAND test_prismo_engine)
endif()

include(GNUInstallDirs)
install(TARGETS prismo_engine EXPORT prismo_engine-targets
  ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR} LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR}
  RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
install(FILES include/prismo_engine.h DESTINATION ${CMAKE_INSTALL_INCLUDEDIR})
install(EXPORT prismo_engine-targets NAMESPACE prismo_engine:: DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/prismo_engine)
