# Third-party notices

## poe2-stash-tracker

The temporary PoE 2 screen source uses the Currency slot layout and frame-ring art from
[`turlockmike/poe2-stash-tracker`](https://github.com/turlockmike/poe2-stash-tracker) (MIT):

- `assets/screen/currency.json` (adapted: the 10 variable/general slots and the large middle slot are
  marked `tracked: false`, and the file is embedded);
- `assets/screen/frames/currency.png`, `essence.png`, `large.png` (copied unchanged).

The digit atlas in `assets/screen/digits.png` was calibrated for the user's 2560x1440 render on
2026-12-01 and is not from that repository. The reference's `digits.pkl` templates did not match this
game's rendered font.

MIT License

Copyright (c) 2026 Payton

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

The frame art and slot map are derived from Path of Exile 2 screenshots. Path of Exile 2 is a
trademark of Grinding Gear Games; this project is not affiliated with or endorsed by Grinding Gear
Games. The screen source is passive: it takes a screenshot and reads it locally. It never reads game
memory, injects input, or sends anything to the game.
