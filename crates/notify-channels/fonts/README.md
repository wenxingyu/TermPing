# TermPing Sans

The Linux notification card embeds two modified subsets of Adobe [Source Han Sans CN 2.005](https://github.com/adobe-fonts/source-han-sans/tree/a4f7cf94edfb9d7ffbdfc4841de276358bd7e0f2/SubsetOTF/CN). Both fonts retain the [SIL Open Font License 1.1](OFL.txt), including the original copyright notice. The license is also embedded in each font.

TermPing Sans Regular (400) is used for body and secondary text. Medium (500) is used for headings and buttons. Each face contains 7,836 Unicode code points, including the 6,763 GB 2312 Han characters. System fonts supply additional glyphs. Neither font needs to be installed.

The subsets use new family and PostScript names. Vertical metrics, hinting, and unused layout features are removed. The upstream font files are cached under `target/source-han` and verified by SHA-256.

To regenerate the files from the repository root, run these commands in a Python 3.11+ environment. Normal Rust builds use the checked-in files directly.

```sh
python -m pip install fonttools==4.68.0
python tools/build-popup-fonts.py
```
