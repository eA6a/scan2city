cmake_minimum_required(VERSION 3.22)
project(mpt_maplibre CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# VULKAN for MapLibre's default android-sdk artifact, GL for android-sdk-opengl
# (set per product flavor in build.gradle.kts).
set(MPT_BACKEND VULKAN CACHE STRING "GPU backend of the layer: VULKAN or GL")
set_property(CACHE MPT_BACKEND PROPERTY STRINGS VULKAN GL)

# Rust core, built by `npm run mobile:android` (cargo-ndk) into ../jniLibs/<abi>/libmpt.so
set(MPT_ROOT ${CMAKE_CURRENT_SOURCE_DIR}/../../../../../..)
add_library(mpt SHARED IMPORTED)
set_target_properties(mpt PROPERTIES IMPORTED_LOCATION ${CMAKE_CURRENT_SOURCE_DIR}/../jniLibs/${ANDROID_ABI}/libmpt.so)

if(MPT_BACKEND STREQUAL "VULKAN")
  # SPIR-V is precompiled into vk_shaders.h (npm run mobile:shaders) so builds need no glslc
  set(MPT_BACKEND_SOURCES vk_renderer.cpp)
  set(MPT_BACKEND_LIBS vulkan)
elseif(MPT_BACKEND STREQUAL "GL")
  set(MPT_BACKEND_SOURCES gl_renderer.cpp lod2_gl.cpp)
  set(MPT_BACKEND_DEFS MPT_LOD2_GL)
  set(MPT_BACKEND_LIBS GLESv3)
else()
  message(FATAL_ERROR "MPT_BACKEND must be VULKAN or GL, got '${MPT_BACKEND}'")
endif()

# lod2_layer.cpp: LoD2 buildings from MLT tiles (GL backend; refused at creation on Vulkan for now)
add_library(mpt_maplibre SHARED mpt_layer.cpp lod2_layer.cpp ${MPT_BACKEND_SOURCES})
target_compile_definitions(mpt_maplibre PRIVATE ${MPT_BACKEND_DEFS})
target_include_directories(mpt_maplibre PRIVATE ${CMAKE_CURRENT_SOURCE_DIR} ${MPT_ROOT}/rust/crates/mpt-ffi/include)
target_compile_options(mpt_maplibre PRIVATE -Wall -Wextra -fvisibility=hidden)
target_link_libraries(mpt_maplibre mpt ${MPT_BACKEND_LIBS} jnigraphics log android)
