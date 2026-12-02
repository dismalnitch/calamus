#!/bin/sh
# Download the test fonts too big to keep in git: Noto for the scripts font
# fallback is tested on, for every script whose letters join as Arabic's
# do and every other that runs right to left; Amiri and Amiri Quran
# (aliftype's) for Arabic and the Quran; and Unicode's Last Resort font. They land in
# fonts/fetched/ (git-ignored), each checked against its SHA-256, so every
# machine tests against the same bytes. Files already there and correct are
# left alone, so running this again costs nothing.
#
# The tests that need these fonts run this themselves when one is missing,
# so `cargo test` is enough on a fresh checkout (with a network).
#
# CALAMUS_FONT_MIRROR=https://... fetches every file from <mirror>/<name>
# instead, for when the fonts are hosted somewhere of tolege's own.
#
# All are SIL Open Font License 1.1.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
dir="$here/fetched"
mkdir -p "$dir"

noto=https://raw.githubusercontent.com/notofonts/notofonts.github.io/4cf78353cd1668040ba8efa13029cd910fcdf9e2/fonts
cjk=https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans/OTF/Japanese
amiri=https://raw.githubusercontent.com/aliftype/amiri/1.003/fonts
resort=https://github.com/unicode-org/last-resort-font/releases/download/18.000

# name, SHA-256, where from
fonts="
NotoSans-Regular.ttf 478c558ea716033cd60c03438f628dfa75694dcf6b5f6d505a2f05fd2b4f3823 $noto/NotoSans/hinted/ttf
NotoSansArabic-Regular.ttf bdff3e5659d67e67def05b33f749683b9376ae819d65d3dd62ac4640b3aaef48 $noto/NotoSansArabic/hinted/ttf
NotoSansDevanagari-Regular.ttf 4e3c66638958c3e2ab5d37f47a8deb89fffeb7be9985c665a519bbc7ba762313 $noto/NotoSansDevanagari/hinted/ttf
NotoSansHebrew-Regular.ttf cdefaf8efd47045f6820928eba84db5bed7557539328952b5f828315485e02ee $noto/NotoSansHebrew/hinted/ttf
NotoSansThai-Regular.ttf 61cf814eec46b294d6ea4401ac295d0cecd5207bd2331dcc5a15e7301d30ee44 $noto/NotoSansThai/hinted/ttf
NotoSansSyriac-Regular.ttf 4440929bf1a47bb50179e8d8495641d208c63d607355e451f29ea2d3e5343290 $noto/NotoSansSyriac/hinted/ttf
NotoSansSyriacEastern-Regular.ttf 5be6ac640695988bf8f334a1300853a2415fc51633b321f7dbcc05c30b2a01ae $noto/NotoSansSyriacEastern/hinted/ttf
NotoSansSyriacWestern-Regular.ttf fecd6eecb3d0bcd959d1fa5eec5eb696f60cb907fb15f292a53ee4bf04e3b3f5 $noto/NotoSansSyriacWestern/hinted/ttf
NotoSansMandaic-Regular.ttf 0ecb2440205b9fe02fce714ddda98bb59892d4f7eacce2c1f12028b172a34de8 $noto/NotoSansMandaic/hinted/ttf
NotoSansManichaean-Regular.ttf 29b281b63ca0d2478017a72abcb6c0b44d36af52a0e4eec2b5622be7c3a9442f $noto/NotoSansManichaean/hinted/ttf
NotoSansPsalterPahlavi-Regular.ttf 9760443febd572a8f98cafc0af252ff64a06793d9dc14a9fea225339aaea9e57 $noto/NotoSansPsalterPahlavi/hinted/ttf
NotoSansSogdian-Regular.ttf 5941add28bf1ecd63ad663cd2116948ee11d48687cd196c20eeeb0913267a026 $noto/NotoSansSogdian/hinted/ttf
NotoSansOldSogdian-Regular.ttf a3b8c9799aab7b9b9170b6eb4955e8d8c58e52c37266faaca168d9fbaea65fec $noto/NotoSansOldSogdian/hinted/ttf
NotoSerifOldUyghur-Regular.ttf c38515e1174b069b5ddf4d4b1a813b44a6bb697bc380a174931024984efece31 $noto/NotoSerifOldUyghur/hinted/ttf
NotoSansChorasmian-Regular.ttf 9d5a0971077f541748b88fa93f8a01c21f6089aaf7fe446b6bd9f20e5300edef $noto/NotoSansChorasmian/hinted/ttf
NotoSansNKo-Regular.ttf c756efb2c40f754107d76fa4e401fc3b8b7edec5cc65db549d3d0236ac6d08a1 $noto/NotoSansNKo/hinted/ttf
NotoSansAdlam-Regular.ttf 4b51541536a7b28142a4571c16dc56e386c05f345ac9739ef8599d8ad4ed5e54 $noto/NotoSansAdlam/hinted/ttf
NotoSansHanifiRohingya-Regular.ttf ce453eaf8807a9a410cdc2ebeb7ae009e90b9e611342ac239aa59b794bdcefdb $noto/NotoSansHanifiRohingya/hinted/ttf
NotoNaskhArabic-Regular.ttf 6f0a92031367b2f5a2078fe9d24f3433122b61a0bad57c423aad8f3c39aa2e6e $noto/NotoNaskhArabic/hinted/ttf
NotoNastaliqUrdu-Regular.ttf 4d05b6821862ca1f3c80c47c80a352b47dd349ab73814f60e377eea311e0e42c $noto/NotoNastaliqUrdu/hinted/ttf
AmiriQuran.ttf 5594121cfcd33d05ea4635b7908d15c0eced0c91aa06469a95354b3369ca2949 $amiri
Amiri-Regular.ttf f810bbd1448031169f237a0de429300bf249d67739800edc3a8587abaed7ffb3 $amiri
NotoSansPhoenician-Regular.ttf b878beb30d6cbd45eb3966e8409caa746ae1987c5fa9856d8e51a7ae36e82d80 $noto/NotoSansPhoenician/hinted/ttf
NotoSansImperialAramaic-Regular.ttf 5b3bd3e7b17591a957bdb22fd411202e37badecabe6386a1b419e60116e3199f $noto/NotoSansImperialAramaic/hinted/ttf
NotoSansNabataean-Regular.ttf 90e722ed5cbcb21996c73a8156d04474a8a0d465f1b90e77a2152f28cf630fd3 $noto/NotoSansNabataean/hinted/ttf
NotoSansPalmyrene-Regular.ttf 8085c705fedb4a01ec4b9044fcf55fa2b389aaf89ac48894f14b538381cfd7b6 $noto/NotoSansPalmyrene/hinted/ttf
NotoSansHatran-Regular.ttf b54b267ebfc38cc63bc233ef31af77c2c0ebcd00cbc49b38035c5923b12ba54f $noto/NotoSansHatran/hinted/ttf
NotoSansElymaic-Regular.ttf 29571749fede39715b09cbadbfedcac089acf33475137a0aac7addd91d333181 $noto/NotoSansElymaic/hinted/ttf
NotoSansOldSouthArabian-Regular.ttf b8e196d9c4f8b634aa599fd8914179df7a00dce5da61a69762931b0c9cbef603 $noto/NotoSansOldSouthArabian/hinted/ttf
NotoSansOldNorthArabian-Regular.ttf 533c06d36744a09dc1df0c7bc4f3022a839cedc354446dca203fe0895317ea3d $noto/NotoSansOldNorthArabian/hinted/ttf
NotoSansAvestan-Regular.ttf 8d10bb90dafaefe8d1258880b9ebf955edf62e48066e96be923dcc695a56d82d $noto/NotoSansAvestan/hinted/ttf
NotoSansInscriptionalPahlavi-Regular.ttf 1776a4a688e99a5c9720058e798fb82775b5763d57553f8912ef0fed3433ccbc $noto/NotoSansInscriptionalPahlavi/hinted/ttf
NotoSansInscriptionalParthian-Regular.ttf 70c2c24e5442cf4ae70af6b8274fccedc4807317fa7c3cf78272349c35bfb506 $noto/NotoSansInscriptionalParthian/hinted/ttf
NotoSansOldTurkic-Regular.ttf 2bdea6041ab232cb5d88e719dac536d387b0830b690c83d4a501d06265d89d84 $noto/NotoSansOldTurkic/hinted/ttf
NotoSansOldHungarian-Regular.ttf 18d354e16832c85da1cfbcc2a13f95f375955fcab69428b03b566d8ab26959e9 $noto/NotoSansOldHungarian/hinted/ttf
NotoSansLydian-Regular.ttf 6dbc48fbf04ae04021c78273492dbab284eb8ffc2cd12fd3d0b61813b123162b $noto/NotoSansLydian/hinted/ttf
NotoSansCypriot-Regular.ttf 0b276172afb0624c811c62daf4b8fb6ce3fa018fef94cbae59f4bbbae367988e $noto/NotoSansCypriot/hinted/ttf
NotoSansMeroitic-Regular.ttf 2baf503fa5c041fd025493de311e45b8680c9f0bb471a8a2418aa4e47a4b7edb $noto/NotoSansMeroitic/hinted/ttf
NotoSansThaana-Regular.ttf 7543935bdcef770c9d3dd54222651b29040e5ec82f3bc58542392b2c7a9cbd3c $noto/NotoSansThaana/hinted/ttf
NotoSansSamaritan-Regular.ttf 430aa9e70b6c500c4267e9ecc5165d15bfefc761d86650101deeb7e07260d5ed $noto/NotoSansSamaritan/hinted/ttf
NotoSansMendeKikakui-Regular.ttf 89496328e57ae33930d147127caf57edb3f23defa835f73ac3f0b1856e16a073 $noto/NotoSansMendeKikakui/hinted/ttf
NotoSansKharoshthi-Regular.ttf 65962c55e28808d8677810f4afe9f3d7af57508a19632628376a34bb3ecfe0fb $noto/NotoSansKharoshthi/hinted/ttf
NotoSerifYezidi-Regular.ttf fb30c28d72e2dd2468a848a2cb282b2781c9ae9b84a9e2e070673edcc4438f7d $noto/NotoSerifYezidi/hinted/ttf
NotoSansCJKjp-Regular.otf 68a3fc98800b2a27b371f2fb79991daf3633bd89309d4ffaa6946fd587f375b5 $cjk
LastResortHE-Regular.ttf cb7c2262cb86a33e7bdfabd0a51746e738b0dd10924126c4530c414c5fc7e4b6 $resort
"

sha() { shasum -a 256 "$1" | cut -d' ' -f1; }

echo "$fonts" | while read -r name want from; do
    [ -n "$name" ] || continue
    file="$dir/$name"
    if [ -f "$file" ] && [ "$(sha "$file")" = "$want" ]; then
        continue
    fi
    url="${CALAMUS_FONT_MIRROR:-$from}/$name"
    echo "fetching $name" >&2
    curl -fsSL --retry 3 -o "$file.part" "$url"
    got=$(sha "$file.part")
    if [ "$got" != "$want" ]; then
        rm -f "$file.part"
        echo "$name from $url has SHA-256 $got, not $want" >&2
        exit 1
    fi
    mv "$file.part" "$file"
done
