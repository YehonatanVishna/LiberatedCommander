add_library(deps_miniaudio INTERFACE)

target_include_directories(deps_miniaudio INTERFACE
    ${CMAKE_CURRENT_SOURCE_DIR}
)

if (WIN32 OR MINGW)
    target_link_libraries(deps_miniaudio INTERFACE
        ole32
        winmm
    )
endif()
