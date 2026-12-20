# Wraps the CLAP build of the plugin as an Audio Unit (AUv2, and with build-auv3.sh an AUv3) for Logic, GarageBand and other
# AU-only hosts, using clap-wrapper. The CLAP is embedded in the .component, so the AU works
# without the CLAP being installed. Run through build.sh, which passes the CLAP's path, the
# bundle name and the version.
cmake_minimum_required(VERSION 3.21)
project(open-delay-au LANGUAGES C CXX OBJC OBJCXX)

set(PLUGIN_CLAP "" CACHE FILEPATH "The universal .clap bundle to wrap")
set(PLUGIN_NAME "" CACHE STRING "The bundle name, as bundler.toml gives it")
set(PLUGIN_VERSION "" CACHE STRING "The plugin's version")
if (NOT EXISTS "${PLUGIN_CLAP}" OR PLUGIN_NAME STREQUAL "" OR PLUGIN_VERSION STREQUAL "")
    message(FATAL_ERROR "Set PLUGIN_CLAP, PLUGIN_NAME and PLUGIN_VERSION, or run au/build.sh")
endif()

# Apple's AudioUnitSDK uses C++17 (std::byte and class template argument deduction).
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# clap-wrapper downloads the CLAP SDK and Apple's AudioUnitSDK itself.
set(CLAP_WRAPPER_DOWNLOAD_DEPENDENCIES ON CACHE BOOL "" FORCE)

include(FetchContent)
FetchContent_Declare(clap-wrapper
    GIT_REPOSITORY https://github.com/free-audio/clap-wrapper.git
    GIT_TAG c3a2531a5e66572b4246fc64271e2103d0de37bb # v0.18.0
    # Makes the CLAP thread check answer for AppKit's main thread only (ADR 0020). Applied once:
    # a build folder that already holds the patched source skips it.
    PATCH_COMMAND sh -c "git apply --reverse --check '${CMAKE_CURRENT_SOURCE_DIR}/clap-wrapper-main-thread.patch' 2>/dev/null || git apply '${CMAKE_CURRENT_SOURCE_DIR}/clap-wrapper-main-thread.patch'"
    UPDATE_DISCONNECTED ON
)
FetchContent_MakeAvailable(clap-wrapper)

add_library(delay_auv2 MODULE)
target_add_auv2_wrapper(
    TARGET delay_auv2
    OUTPUT_NAME "${PLUGIN_NAME}"
    BUNDLE_IDENTIFIER "com.hamelatoire.delay"
    BUNDLE_VERSION "${PLUGIN_VERSION}"

    # An effect, so hosts put it in an audio track's insert slots. The codes identify the AU
    # in saved projects, so never change them. Apple reserves all-lowercase manufacturer codes.
    INSTRUMENT_TYPE "aufx"
    MANUFACTURER_NAME "Hamelatoire"
    MANUFACTURER_CODE "Hmlt"
    SUBTYPE_CODE "Dlay"

    MACOS_EMBEDDED_CLAP_LOCATION "${PLUGIN_CLAP}"
)

# The AUv3 (ADR 0020): an app extension inside a small host app, for hosts that load only
# AUv3 and for sandboxed, out-of-process loading. clap-wrapper can only link an appex with the
# Xcode generator, so au/build-auv3.sh configures this file with -G Xcode and builds the app.
if (CMAKE_GENERATOR STREQUAL "Xcode")
    add_executable(delay_auv3)
    target_add_auv3_wrapper(
        TARGET delay_auv3
        OUTPUT_NAME "${PLUGIN_NAME}"
        # The appex's identifier must be the host app's plus a suffix.
        BUNDLE_IDENTIFIER "com.hamelatoire.delay-auv3.extension"
        BUNDLE_VERSION "${PLUGIN_VERSION}"

        # Its own subtype, never the AUv2's: with the same codes the system would pick one of
        # the two for every saved project. Like the AUv2's codes, never change these.
        INSTRUMENT_TYPE "aufx"
        MANUFACTURER_NAME "Hamelatoire"
        MANUFACTURER_CODE "Hmlt"
        SUBTYPE_CODE "Dly3"

        ENTITLEMENTS "${CMAKE_CURRENT_SOURCE_DIR}/auv3.entitlements"
        MACOS_EMBEDDED_CLAP_LOCATION "${PLUGIN_CLAP}"
    )

    # The host app the system registers the extension from. Opening it once registers the AUv3;
    # it also plays the plugin on its own.
    add_executable(delay_auv3_app)
    target_add_auv3_standalone_wrapper(
        TARGET delay_auv3_app
        OUTPUT_NAME "${PLUGIN_NAME} AUv3"
        BUNDLE_IDENTIFIER "com.hamelatoire.delay-auv3"
        BUNDLE_VERSION "${PLUGIN_VERSION}"
        AUV3_TARGET delay_auv3
        AU_TYPE "aufx"
        AU_SUBTYPE "Dly3"
        AU_MANUFACTURER "Hmlt"
    )
endif()
