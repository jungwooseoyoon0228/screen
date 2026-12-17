# airplay-bridge: AirPlay-Empfang mit dem Protokollteil von UxPlay (GPL-3).
# Baut mit MSYS2 UCRT64 (gcc). Gibt Bild/Ton/Ereignisse über stdout an die Rust-App.
cmake_minimum_required(VERSION 3.13)
project(airplay_bridge C CXX)

set(CMAKE_C_STANDARD 99)
set(CMAKE_C_EXTENSIONS ON)
set(NO_MARCH_NATIVE ON CACHE BOOL "" FORCE)   # Exe soll auch auf PCs von Freunden laufen

if(NOT UXPLAY_DIR)
  set(UXPLAY_DIR "$ENV{HOME}/UxPlay")
endif()
message(STATUS "UxPlay-Quellen: ${UXPLAY_DIR}")

add_subdirectory(${UXPLAY_DIR}/lib/llhttp     ${CMAKE_BINARY_DIR}/ux/llhttp)
add_subdirectory(${UXPLAY_DIR}/lib/playfair   ${CMAKE_BINARY_DIR}/ux/playfair)
add_subdirectory(${UXPLAY_DIR}/lib/fairplay_v2 ${CMAKE_BINARY_DIR}/ux/fairplay_v2)
# eigene mDNS-Kopie: meldet sich auf allen Netzwerkkarten an (iPhone per USB-Hotspot)
add_subdirectory(${CMAKE_CURRENT_SOURCE_DIR}/mdnsd ${CMAKE_BINARY_DIR}/ux/mdnsd)
add_subdirectory(${UXPLAY_DIR}/lib            ${CMAKE_BINARY_DIR}/ux/lib)

find_package(PkgConfig REQUIRED)
# FFmpeg: bevorzugt die schlanke statische Version aus ffmpeg-mini.sh (nur Ton-Decoder, keine DLLs),
# sonst das FFmpeg-Paket von MSYS2 (bringt viele DLLs mit)
if(FFMPEG_MINI AND EXISTS "${FFMPEG_MINI}/lib/libavcodec.a")
  set(ENV{PKG_CONFIG_PATH} "${FFMPEG_MINI}/lib/pkgconfig")
  unset(__pkg_config_checked_AVMINI CACHE)   # immer neu abfragen (ffmpeg-mini kann neu gebaut sein)
  pkg_check_modules(AVMINI REQUIRED libavcodec libavutil)
  set(AV_INCLUDE_DIRS ${AVMINI_STATIC_INCLUDE_DIRS} ${AVMINI_INCLUDE_DIRS})
  set(AV_LIBS ${AVMINI_STATIC_LDFLAGS})
  message(STATUS "FFmpeg: schlanke statische Version aus ${FFMPEG_MINI}")
else()
  pkg_check_modules(AV REQUIRED libavcodec libavutil)
  set(AV_LIBS ${AV_LINK_LIBRARIES})
  message(STATUS "FFmpeg: MSYS2-Paket (DLLs)")
endif()
find_package(OpenSSL REQUIRED)

add_executable(airplay-bridge bridge.c)
target_include_directories(airplay-bridge PRIVATE ${UXPLAY_DIR}/lib ${AV_INCLUDE_DIRS})
target_link_libraries(airplay-bridge airplay ${AV_LIBS} OpenSSL::Crypto m)
if(WIN32)
  target_link_libraries(airplay-bridge ws2_32 iphlpapi bcrypt)
  target_link_options(airplay-bridge PRIVATE -static-libgcc)
endif()
