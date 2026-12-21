# - Try to find PortMidi
# Once done, this will define
#
#  PortMidi_FOUND - system has PortMidi
#  PortMidi_INCLUDE_DIRS - the PortMidi include directories
#  PortMidi_LIBRARIES - link these to use PortMidi
#  PortMidi_VERSION - detected version of PortMidi
#
# See documentation on how to write CMake scripts at
# http://www.cmake.org/Wiki/CMake:How_To_Find_Libraries

include(LibFindMacros)

find_path(PortMidi_INCLUDE_DIR NAMES portmidi.h)
find_library(PortMidi_LIBRARY NAMES portmidi)
find_library(PortTime_LIBRARY NAMES porttime)

set(PortMidi_PROCESS_INCLUDES PortMidi_INCLUDE_DIR)
set(PortMidi_PROCESS_LIBS PortMidi_LIBRARY)
# Porttime library is merged to Portmidi in new versions, so
# we work around problems by adding it only if it's present
if (${PortTime_LIBRARY})
	set(PortMidi_PROCESS_LIBS PortMidi_PROCESS_LIBS PortTime_LIBRARY)
endif (${PortTime_LIBRARY})

libfind_process(PortMidi)
mark_as_advanced(PortTime_LIBRARY)

# The Rust input adapter borrows the common device prefix and reads
# exactly one PmEvent. Check the target headers even when cross-building.
if(PortMidi_FOUND)
    include(CMakePushCheckState)
    include(CheckCSourceCompiles)
    cmake_push_check_state(RESET)
    set(CMAKE_REQUIRED_INCLUDES ${PortMidi_INCLUDE_DIRS})
    check_c_source_compiles([=[
        #include <stddef.h>
        #include <portmidi.h>
        typedef char event_layout[
            sizeof(PmEvent) == 8 && offsetof(PmEvent, message) == 0 &&
            offsetof(PmEvent, timestamp) == 4 ? 1 : -1];
        typedef char info_layout[
            sizeof(PmDeviceID) == 4 && sizeof(PmError) == 4 &&
            offsetof(PmDeviceInfo, name) == 2 * sizeof(void*) &&
            offsetof(PmDeviceInfo, input) == 3 * sizeof(void*) &&
            offsetof(PmDeviceInfo, opened) == 3 * sizeof(void*) + 8 ? 1 : -1];
        int main(void) { return 0; }
    ]=] PORTMIDI_INPUT_LAYOUT)
    cmake_pop_check_state()
    if(NOT PORTMIDI_INPUT_LAYOUT)
        message(FATAL_ERROR "Unsupported PortMidi device or event layout")
    endif()
endif()
