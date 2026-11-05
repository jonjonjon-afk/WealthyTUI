$ cargo build --release
   Compiling icy_sixel v0.5.1
   Compiling stash-tui v0.1.0 (/home/wps/Projects/wealthy)
    Finished `release` profile [optimized] target(s) in 27.00s
$ ./target/release/stash-tui --source mock --demo-history 30d
(run in tmux 110x100; first 6 lines and last line)
┌ Wealth ─────────────────────────────────────────┐┌ Breakdown ──────────────────────────────────────────────┐
│[Total]  Hourly    Lifetime   1D  [7D]  30D      ││[Divines]  Percentage                                    │
│129.9d  0.062d/h  ·  all tabs                    ││90.3d         15.8d         8.1d          5.7d           │
│Synced 11 min ago · read 11 min ago              ││Currency      Fragments     Essences      Delirium Orbs  │
│132.9d│                                          ││5.4d          1.4d          1.4d          8.4c           │
│      │                                        ⢀⢀││Skill Gems    Maps          Scarabs       Tablets        │
...
stash-tui · source=mock · game=poe2 · league=Forbidden Rites · prices 0/0 · divine Δn/a · db /home/wps/.local…
