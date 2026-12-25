#!/bin/bash
# Renders the demo reel: render.sh beat.wav out.mp4 [WIDTHxHEIGHT]. Needs ffmpeg and a built onda-film.
set -e
WAV=$1; OUT=$2; SIZE=${3:-1920x1080}; BIN=${ONDA_FILM:-target/quick/onda-film}; T=$(mktemp -d)
part() { # name, first beat, last beat
  "$BIN" --reel 1 --wav "$WAV" --from "$2" --to "$3" --size "$SIZE" 2> "$T/$1.log" |
    ffmpeg -v error -y -f rawvideo -pix_fmt rgba -s "$SIZE" -r 60 -i - \
      -vf "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p" -c:v libx264 -preset medium -crf 15 \
      -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv "$T/$1.mp4"
}
part a 8 24 & A=$!; part b 24 40 & B=$!; part c 40 62 & C=$!
wait $A; wait $B; wait $C
printf "file '%s'\n" "$T"/{a,b,c}.mp4 > "$T/list"
# beat 8 at 140 BPM is 3.428571 s into the song; 54 beats are 23.142857 s
ffmpeg -v error -y -f concat -safe 0 -i "$T/list" -ss 3.428571 -t 23.142857 -i "$WAV" \
  -map 0:v -map 1:a -c:v copy -af "afade=t=in:d=0.05,afade=t=out:st=22.2:d=0.94" -c:a aac -b:a 256k -movflags +faststart "$OUT"
ffprobe -v error -show_entries stream=codec_name,width,height,nb_frames,duration -of csv=p=0 "$OUT"
