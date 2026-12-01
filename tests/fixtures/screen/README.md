# Synthetic screen fixtures

`currency.png` is **synthetic**: `scripts/make_screen_fixture.py` composes the MIT frame ring and
the calibrated digit glyphs onto a blank canvas. It is not a game capture and contains no personal
stash data. The real screenshots used for calibration stay outside the repository.

Regenerate with:

```bash
uv run --with opencv-python-headless --with numpy python scripts/make_screen_fixture.py
```

`make e2e` runs the screen source with `--screen-fixture tests/fixtures/screen/currency.png`.
