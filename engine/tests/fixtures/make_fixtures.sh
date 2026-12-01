#!/bin/sh
# Makes the tag fixtures in this folder again. They are one second of silence each, with made-up tags and two
# drawn pictures, so nothing here is anyone's music or artwork. Needs FFmpeg. Run it from this folder.
set -e
ff() { ffmpeg -nostdin -v error -y "$@"; }
sil="-f lavfi -t 1 -i anullsrc=r=22050:cl=mono"

# two pictures: a square front cover and a wide back cover (and the wide one on its own)
ff -f lavfi -i "color=c=0x2255aa:s=96x96,drawbox=x=24:y=24:w=48:h=48:c=white:t=fill" -frames:v 1 front.jpg
ff -f lavfi -i "color=c=0xaa5522:s=160x90,drawbox=x=0:y=0:w=80:h=90:c=black:t=fill" -frames:v 1 wide.jpg

# MP3, ID3v2.3, a front cover, two genres, an ISRC, an album artist
ff $sil -i front.jpg -map 0:a -map 1:v -c:a libmp3lame -b:a 32k -c:v copy -id3v2_version 3 -write_id3v1 0 \
  -metadata title="Tagged Title" -metadata artist="Tagged Artist" -metadata album="Tagged Album" \
  -metadata album_artist="Various Artists" -metadata date="2019" -metadata track="3/12" -metadata disc="1/2" \
  -metadata genre="Funk; Soul" -metadata TSRC="US-ABC-19-00042" \
  -metadata:s:v title="Album cover" -metadata:s:v comment="Cover (front)" -disposition:v attached_pic tagged.mp3
# MP3 with a back cover first and the front cover second
ff $sil -i wide.jpg -i front.jpg -map 0:a -map 1:v -map 2:v -c:a libmp3lame -b:a 32k -c:v copy -id3v2_version 3 \
  -write_id3v1 0 -metadata title="Two Pictures" -metadata artist="Tagged Artist" \
  -metadata:s:v:0 comment="Cover (back)" -metadata:s:v:1 comment="Cover (front)" \
  -disposition:v:0 attached_pic -disposition:v:1 attached_pic two-pictures.mp3
# MP3 whose only picture is wide
ff $sil -i wide.jpg -map 0:a -map 1:v -c:a libmp3lame -b:a 32k -c:v copy -id3v2_version 3 -write_id3v1 0 \
  -metadata title="Wide Cover" -metadata artist="Tagged Artist" \
  -metadata:s:v comment="Cover (front)" -disposition:v attached_pic wide-cover.mp3
# MP3 with no tags at all
ff $sil -c:a libmp3lame -b:a 32k -id3v2_version 0 -write_id3v1 0 -map_metadata -1 -fflags +bitexact untagged.mp3
# MP3 with an ID3v1 tag only: its 128 bytes written by hand at the end (TAG, title, artist, album, year, comment,
# then genre 255 for none), each text field padded with spaces to its width
{ cat untagged.mp3; printf 'TAG%-30s%-30s%-30s%4s%-30s\377' "Old Title" "Old Artist" "Old Album" "1987" ""; } > id3v1.mp3
# the other containers
ff $sil -c:a aac -b:a 32k -metadata title="Tagged Title" -metadata artist="Tagged Artist" \
  -metadata album="Tagged Album" -metadata date="2019" -metadata track="3" -metadata genre="Funk" tagged.m4a
ff $sil -c:a flac -metadata title="Tagged Title" -metadata artist="Tagged Artist" -metadata album="Tagged Album" \
  -metadata date="2019-05-17" -metadata tracknumber="3" -metadata genre="Funk" -metadata ISRC="USABC1900042" tagged.flac
ff $sil -c:a libvorbis -q:a 0 -metadata title="Tagged Title" -metadata artist="Tagged Artist" \
  -metadata album="Tagged Album" -metadata date="2019" -metadata tracknumber="3" tagged.ogg
ff -f lavfi -t 1 -i anullsrc=r=48000:cl=mono -c:a libopus -b:a 16k -metadata title="Tagged Title" \
  -metadata artist="Tagged Artist" -metadata album="Tagged Album" -metadata date="2019" tagged.opus
ff -f lavfi -t 1 -i anullsrc=r=8000:cl=mono -c:a pcm_s16le -metadata title="Tagged Title" \
  -metadata artist="Tagged Artist" -metadata album="Tagged Album" tagged.wav
ff -f lavfi -t 1 -i anullsrc=r=8000:cl=mono -c:a pcm_s16be -write_id3v2 1 -metadata title="Tagged Title" \
  -metadata artist="Tagged Artist" -metadata album="Tagged Album" tagged.aiff
# a tag block cut off in its middle: the first 300 bytes of the tagged MP3, then audio with no header
head -c 300 tagged.mp3 > truncated.mp3
cat untagged.mp3 >> truncated.mp3
# a FLAC file cut off inside its header, and a text file with an audio ending
head -c 20 tagged.flac > broken.flac
printf 'this is a text file with the wrong ending\n' > not-audio.mp3
ls -l
