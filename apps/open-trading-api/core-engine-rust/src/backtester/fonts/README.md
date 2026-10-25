# Factsheet font

NanumGothic-Regular.ttf is the unmodified Nanum Gothic Regular font from
[Google Fonts / NHN](https://github.com/google/fonts/tree/133ccbee9a8b408eb71f31a36ccb9116f5c695ad/ofl/nanumgothic),
redistributed under SIL OFL 1.1; see [OFL.txt](OFL.txt).

The Rust binary includes these exact bytes. PDF output embeds the complete
TrueType font as a CIDFontType2 with per-document CIDToGIDMap, widths and
ToUnicode CMap. No build-time downloads, system fonts or font conversion tools
are needed. Docker copies the license to `/app/licenses/NanumGothic-OFL.txt`.
The complete font keeps all 11,172 modern Hangul syllables available for dynamic
strategy names; it also includes Latin and symbols, but no Hanja. Hanja and
other missing glyphs appear as blanks in the PDF. It is not a universal Unicode
font (for example, emoji and scripts absent from the font are outside its
coverage). Font replacement must preserve OFL notices and update coverage
checks; never subset only the current fixture's text.

— Codx
