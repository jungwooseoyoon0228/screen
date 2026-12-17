# SynqX: angepasste Kopie von UxPlay lib/mdnsd (mDNS auf allen Netzwerkkarten, USB bevorzugt)
aux_source_directory(. dnssd_src)
set(DIR_SRCS ${dnssd_src})
include_directories(. ${UXPLAY_DIR}/lib/mdnsd)
add_library( dnssd
        STATIC
        ${DIR_SRCS})
