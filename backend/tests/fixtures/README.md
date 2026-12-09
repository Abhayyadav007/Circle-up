# Test media fixtures

Generated with ffmpeg itself (synthetic test patterns, no third-party media):

```sh
ffmpeg -f lavfi -i testsrc2=size=1280x720:rate=24:duration=3 -f lavfi -i sine=frequency=440:duration=3 \
  -c:v libx264 -preset veryslow -crf 40 -pix_fmt yuv420p -c:a aac -b:a 32k -shortest -movflags +faststart sample_720p.mp4
ffmpeg -f lavfi -i testsrc2=size=426x240:rate=24:duration=2 \
  -c:v libx264 -preset veryslow -crf 38 -pix_fmt yuv420p -an tiny_240p.mp4
ffmpeg -f lavfi -i sine=frequency=440:duration=2 -c:a libmp3lame -b:a 32k audio_only.mp3
: > empty.mp4
```
