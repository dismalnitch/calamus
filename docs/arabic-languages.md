# Languages `calamus-arabic` could cover

Every language or script that could fit the crate: anything written in the Arabic script, plus the other scripts whose letters join the same way (the Aramaic side and its descendants).

This list is from general knowledge, not checked entry by entry against sources. Treat the marks as a first sort to argue with, and the "needs" column as leads to verify against real fonts.

## Marks

| Mark | Meaning |
|---|---|
| **A** | Active: large community that types and reads this on screens today. |
| **m** | Minority: small community, or the Arabic script is the lesser of two scripts in use. |
| **L** | Little digital use: written by hand or in print, rarely typed. |
| **H** | Historical: no longer written this way. Not a realistic user base. |
| **S** | Studied: scholarly editions, dictionaries or research are written in or about it, or will be. |

A row can carry several. **H S** rows are the ones a scholar's editor has to handle even though nobody writes them natively any more.

## The starting list

| Language | Marks | Style | Needs beyond plain Arabic |
|---|---|---|---|
| Arabic (standard) | A S | Naskh | The baseline. Full harakat for vocalized text. |
| Arabic, Quranic | A S | Naskh (Uthmani) | Many extra annotation marks, small letters, stop signs; open-form tanwin; often its own fonts. Hardest mark stacking in the script. |
| Persian (Farsi, Dari) | A S | Naskh; Nastaliq for display and poetry | پ چ ژ گ; Farsi yeh ی and keheh ک; zero-width non-joiner inside words; own digit forms ۴ ۵ ۶. |
| Urdu | A S | Nastaliq | ٹ ڈ ڑ ں ھ ے; yeh barree; Urdu digit forms; sloping baseline, so join-lengthening by tatweel rarely suits. |
| Pashto | A S | Naskh | ټ ډ ړ ڼ ښ ږ څ ځ; five yehs (ي ې ی ۍ ئ). |
| Kurdish, Sorani | A S | Naskh | Vowels written as letters: ە ێ ۆ; ڕ ڵ ڤ; heh-doachashmee use differs from Urdu. |
| Sindhi | A S | Naskh | The largest letter set (52), many four-dot letters; some digit forms of its own. |
| Uyghur | A S | Naskh | Vowels as letters, some with hamza seats; **hyphenates at line ends**, unlike the rest; lam-alef required. |
| Syriac (Classical) | S, m | Estrangela, Serto, East Syriac | See "Other joining scripts" below. |

**Tested** (`tests/it/layout/quran.rs`): the Quran's marks and signs in Amiri Quran and Noto Naskh Arabic, and Nastaliq's sloping words in Noto Nastaliq Urdu. The glyphs are there and placed; whether the page reads right is for a reader to say.

**Uyghur hyphenation** contradicts the "no hyphenation" rule for the script as a whole. It needs its own decision.

## Dialects of Arabic

Written dialects use the standard script, so they need no rules of their own. The exceptions are extra letters for sounds standard Arabic lacks.

| Dialect | Marks | Needs |
|---|---|---|
| Egyptian | A | Occasionally چ for /ʒ/, ڤ, پ in loanwords. |
| Levantine (Syrian, Lebanese, Palestinian, Jordanian) | A | Nothing extra. Lebanese is part of this group. |
| Gulf, Iraqi | A | چ گ پ in Iraqi. |
| Maghrebi (Moroccan, Algerian, Tunisian) | A | ڤ ڭ پ; three-dot gaf ڨ in Tunisia and Algeria. |
| Maghribi manuscript tradition | H S | Feh with dot below, qaf with one dot above (ڢ ڧ); Maghribi hand. |
| Hassaniya, Sudanese, Yemeni, Chadian | A / L | Nothing extra. |
| Maltese | — | Written in Latin. Out of scope. |

## Iranian and neighbouring languages

| Language | Marks | Style | Notes |
|---|---|---|---|
| Kurdish, Kurmanji (Iraq, Iran) | m | Naskh | Sorani's alphabet; Latin elsewhere. |
| Balochi | m L S | Naskh / Nastaliq | No single standard spelling. |
| Azerbaijani (Iran) | A, m | Naskh | Latin in Azerbaijan itself. |
| Luri, Bakhtiari, Gilaki, Mazandarani, Talysh | m L | Naskh | Persian alphabet with small additions. |
| Hazaragi, Aimaq | m L | Naskh | Written as Dari. |
| Turkmen (Iran, Afghanistan) | m L | Naskh | Latin in Turkmenistan. |
| Uzbek (Afghanistan) | m L | Naskh | Latin and Cyrillic in Uzbekistan. |
| Tajik | — | — | Cyrillic. Out of scope; its Arabic-script form is Dari. |

## South Asia

| Language | Marks | Style | Notes |
|---|---|---|---|
| Punjabi (Shahmukhi) | A S | Nastaliq | Urdu's letters plus ݨ and ࣇ. |
| Saraiki | A, m | Nastaliq | Implosives with extra dots: ٻ ڄ ݙ ڳ. |
| Kashmiri | A, m S | Nastaliq | Many vowel marks and letters of its own; Kashmiri yeh. |
| Hindko, Pahari-Pothwari | m L | Nastaliq | Urdu's alphabet. |
| Brahui | m L S | Nastaliq | One extra letter (ڷ). |
| Balti, Shina, Khowar, Burushaski, Kohistani, Torwali, Kalasha | m L S | Nastaliq | Small communities; each has added letters, several only recently encoded. Studied by linguists. |
| Rohingya | m L | Naskh | Tone marks; also has its own script (Hanifi, below). |
| Arwi (Tamil in Arabic script) | H S, L | Naskh | Religious texts; extra letters for Tamil sounds. |
| Arabi Malayalam | L S | Naskh | Still used for religious teaching in Kerala. |
| Dobhashi Bengali, Sylheti | H S | Naskh | Historical literature. |

## Turkic and Central Asia

| Language | Marks | Style | Notes |
|---|---|---|---|
| Ottoman Turkish | H S | Naskh, Ruqah, Divani | Dead as a daily script since 1928, but a very large scholarly field: archives, editions, dictionaries. |
| Chagatai | H S | Nastaliq | Classical literary language of Central Asia. |
| Kazakh (China, Iran, Afghanistan) | A, m | Naskh | High hamza as a vowel-harmony mark. |
| Kyrgyz (China) | m | Naskh | As Kazakh. |
| Tatar, Bashkir, Crimean Tatar (old spellings) | H S | Naskh | Replaced by Cyrillic and Latin. |
| Salar, Dongxiang | m L | — | Rare. |

## Southeast Asia

| Language | Marks | Style | Notes |
|---|---|---|---|
| Malay (Jawi) | A, m S | Naskh | ڠ ڽ ݢ ۏ ڤ چ; official in Brunei, religious and cultural use in Malaysia, Pattani. |
| Acehnese, Minangkabau, Banjar | m L S | Naskh | Jawi variants. |
| Javanese, Sundanese, Madurese (Pegon) | L S | Naskh | Islamic schools; extra letters, often fully vowelled. |
| Tausug, Maguindanaon, Maranao | m L | Naskh | Southern Philippines. |
| Cham (Western) | m L | Naskh | Cambodia. |

## Africa (Ajami)

| Language | Marks | Style | Notes |
|---|---|---|---|
| Hausa | A, m S | Hausawi / Naskh | Latin dominates; Ajami still printed. African feh, qaf and noon forms; Warsh-style letters. |
| Fula (Pulaar, Fulfulde) | m L S | Naskh | Also has Adlam (below). |
| Wolof (Wolofal) | m L S | Naskh | Senegal; active in religious circles. |
| Mandinka, Bambara, Soninke | m L S | Naskh | Also N'Ko for Manding (below). |
| Kanuri, Yoruba, Songhay, Tamasheq | H S, L | Naskh | Manuscript traditions (Timbuktu and others). |
| Swahili | H S | Naskh | Latin today; large manuscript and poetry corpus. |
| Somali (Wadaad's writing) | H S | Naskh | Latin since 1972. |
| Harari, Oromo, Afar, Tigre, Beja | m L, H S | Naskh | Mostly historical or informal. |
| Nubian languages | L | Naskh | Informal. |
| Comorian | A, m | Naskh | Alongside Latin. |
| Malagasy (Sorabe) | H S | Naskh | Manuscripts. |
| Berber languages (Tachelhit, Kabyle, others) | m L S | Maghribi / Naskh | Competes with Latin and Tifinagh; medieval manuscripts studied. |
| Afrikaans (Arabic Afrikaans) | H S | Naskh | Cape Muslim texts, 19th century. |

## Europe and the Caucasus

| Language | Marks | Notes |
|---|---|---|
| Aljamiado (Spanish, Portuguese, Mozarabic) | H S | A well-studied manuscript corpus. |
| Bosnian (Arebica) | H S | |
| Albanian (Elifba) | H S | |
| Belarusian, Polish (Lipka Tatar Arabitsa) | H S | |
| Greek in Arabic script | H S | Rare. |
| Chechen, Ingush, Avar, Lak, Dargwa, Lezgian, Kumyk, Circassian (Ajam) | H S | Replaced by Cyrillic; Chechen Ajam sees some revival. |

## China

| Language | Marks | Notes |
|---|---|---|
| Chinese (Xiao'erjing) | L S | Mandarin in Arabic script among Hui; declining. |
| Dungan (old spelling) | H S | Cyrillic today. |

## Other joining scripts

These are not Arabic script but join the same way, and Unicode's joining data covers them. The shaper handles their forms; the crate's join-lengthening would need a rule set for each, and most have none.

`tests/it/layout/joining.rs` runs each of these (bar the vertical ones) through the typesetter in its Noto face.

| Script | Languages | Marks | Notes |
|---|---|---|---|
| Syriac | Classical Syriac | S | Liturgy and a large scholarly field. Three hands (Estrangela, Serto, East Syriac), chosen by font. |
| Syriac | Assyrian, Chaldean, Turoyo (Neo-Aramaic) | A, m S | Living but small and scattered. |
| Syriac | Garshuni (Arabic in Syriac letters) | H S | |
| Syriac | Suriyani Malayalam | H S | Extra letters encoded for it. |
| Mandaic | Mandaic | m L S | Very small community; studied. Every letter joins; own ligatures. |
| N'Ko | Manding languages | A, m | Living, taught, typed. Own digits, tone marks, and its own lengthening character (U+07FA) instead of the tatweel. |
| Adlam | Fula | A, m | Recent, growing. Joined, and has capitals. |
| Hanifi Rohingya | Rohingya | m L | Recent script. |
| Mongolian, Manchu, Sibe | | A, m S | Joined but vertical. Not realistic for this crate. |
| Sogdian, Manichaean, Psalter Pahlavi, Chorasmian | | H S | Specialist scholarly use only. Tested: they join. |
| Old Uyghur | | H S | Tested: letters draw, right to left, but **unjoined**. The shaper (rustybuzz 0.20.1) doesn't choose the font's joining forms. Traditionally vertical. |
| Old Sogdian | | H S | Letters stand apart; nothing to join. Tested. |
| Phags-pa | | H S | Vertical only. Waits with Mongolian. |

## Right to left, letters apart

Nothing for this crate to do: these need direction and a font. `tests/it/layout/apart.rs` runs each through the typesetter in its Noto face, and all pass.

| Script | Marks | Notes |
|---|---|---|
| Thaana (Dhivehi) | A | The Maldives' national script. Vowels are marks on letters; tested. |
| Samaritan | m L S | Liturgical. Vowel and accent marks; tested. |
| Yezidi | m L | Recently revived. |
| Mende Kikakui | L | Sierra Leone; nearly gone. |
| Phoenician, Imperial Aramaic, Nabataean, Palmyrene, Hatran, Elymaic | H S | The Aramaic family. |
| Old South Arabian, Old North Arabian | H S | |
| Avestan, Inscriptional Pahlavi, Inscriptional Parthian | H S | Avestan is still used in Zoroastrian liturgy. |
| Kharoshthi | H S | Gandhari Buddhist texts. Consonants stack and vowels are marks; both tested. |
| Old Turkic, Old Hungarian | H S | Old Hungarian has a hobbyist revival. |
| Lydian, Cypriot, Meroitic | H S | |
| Garay (Wolof) | m L | No Noto face at the pinned commit. Untested. |

## Out of scope

| Script | Why |
|---|---|
| Coptic | Derived from Greek, runs left to right, letters don't join. |
| Hebrew | The Hebrew work covers it. Judeo-Arabic and Judeo-Persian are Hebrew script. |
| Egyptian hieroglyphs, Etruscan, early Greek | Often written right to left, but left to right in Unicode. They'd need a way to override direction by hand, which calamus doesn't have. |

## A first cut

- **Build and test for:** the starting list, plus Punjabi (Shahmukhi), Kashmiri, Malay (Jawi) and Kazakh. Large, typing communities, each with letters or forms the others lack.
- **Scholarly targets:** Quranic Arabic, Classical Syriac, Ottoman Turkish, Chagatai, Aljamiado, Maghribi manuscripts, the West African Ajami traditions.
- **Get for free:** most minority languages written in Persian's or Urdu's alphabet, once those two work and the fonts carry the extra letters.
- **Leave:** Mongolian and the historical joining scripts, unless a specific scholar asks.
