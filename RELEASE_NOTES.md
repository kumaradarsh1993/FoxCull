<!-- NO VERSION HEADING IN THIS FILE. release.yml pastes it verbatim into the
     release body; the GitHub release title is the version source. -->

## Fixed: an export from Edit could get stuck

In nightlies .21, .22 and .23, exporting a film with several clips and sounds could stop partway
and never finish. **If you have one of those, please update.**

- **Exports on NVIDIA cards are the right size now.** They could be twice as big as needed.
- **If an export fails, FoxCull tells you why,** and doesn't leave an empty file behind.
- **Quitting during an export really stops it.**

The new Edit window, the shorter menus and exports on older NVIDIA cards came in the three
nightlies before this one.
