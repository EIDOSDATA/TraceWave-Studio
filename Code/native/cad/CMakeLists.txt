cmake_minimum_required(VERSION 3.24)
project(TraceWaveCadWorker LANGUAGES CXX)

find_package(OpenCASCADE 7.9.3 EXACT REQUIRED COMPONENTS
    FoundationClasses ModelingData ModelingAlgorithms Visualization ApplicationFramework DataExchange)

include(FetchContent)
FetchContent_Declare(nlohmann_json
    URL https://github.com/nlohmann/json/releases/download/v3.12.0/json.tar.xz
    URL_HASH SHA256=42f6e95cad6ec532fd372391373363b62a14af6d771056dbfc86160e6dfff7aa
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE)
FetchContent_MakeAvailable(nlohmann_json)

add_executable(tracewave-cad-worker worker.cpp assembly.cpp)
target_compile_features(tracewave-cad-worker PRIVATE cxx_std_20)
target_include_directories(tracewave-cad-worker SYSTEM PRIVATE "${OpenCASCADE_INCLUDE_DIR}")
target_link_libraries(tracewave-cad-worker PRIVATE
    nlohmann_json::nlohmann_json
    TKernel TKMath TKG2d TKG3d TKGeomBase TKBRep TKGeomAlgo TKTopAlgo TKPrim
    TKBO TKBool TKMesh TKXCAF TKDESTEP TKXSBase TKCDF TKLCAF TKCAF TKService)
if(MSVC)
    target_compile_options(tracewave-cad-worker PRIVATE /utf-8 /W4)
else()
    target_compile_options(tracewave-cad-worker PRIVATE -Wall -Wextra -Wpedantic)
endif()
