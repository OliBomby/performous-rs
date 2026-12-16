install(FILES license/Apache-2.0-CompactEncDet.txt DESTINATION "${SHARE_INSTALL}/license")

if(UNIX)
	add_subdirectory(man)
endif(UNIX)
