# Recordings in the ride sound

Everything you hear on a ride is made as it plays, except the recordings
listed here. Each is public domain or CC0, so it can ship with the app with
no conditions. Credit is given anyway.

All originals were fetched from Wikimedia Commons on 8 December 2026. The
licence of each was read from its Commons file page (the "Licensing"
section and the API's `LicenseShortName`). `cut.sh` makes every clip from
the originals. It takes the part listed, high-passes it to drop wind and
handling rumble, fades the ends (15 ms in, 30 ms out) and normalises it.
Calls are normalised to -3 dBFS peak, loops to -20 dBFS mean. It then
encodes them as mono Ogg Vorbis (quality 3). Vorbis can push a peak up by
a few dB, so the script decodes each file and re-encodes it quieter until
it stays under -1 dBFS.

## The originals

| # | Commons file | Author | Licence |
|---|---|---|---|
| 1 | [404114 felix-blume toucans-singing-in-the-amazonian-rainforest-brazil.ogg](https://commons.wikimedia.org/wiki/File:404114_felix-blume_toucans-singing-in-the-amazonian-rainforest-brazil.ogg) | Felix Blume | CC0 |
| 2 | [Chickens demanding food.ogg](https://commons.wikimedia.org/wiki/File:Chickens_demanding_food.ogg) | alys | Public domain |
| 3 | [Corner of a sheep field in summer.ogg](https://commons.wikimedia.org/wiki/File:Corner_of_a_sheep_field_in_summer.ogg) | earthcalling | Public domain |
| 4 | [Cow in Vezo.ogg](https://commons.wikimedia.org/wiki/File:Cow_in_Vezo.ogg) | Gasybeaugosse2020 | CC0 |
| 6 | [Gull 1.ogg](https://commons.wikimedia.org/wiki/File:Gull_1.ogg) | avphillips | Public domain |
| 7 | [Gull 2.ogg](https://commons.wikimedia.org/wiki/File:Gull_2.ogg) | avphillips | Public domain |
| 8 | [Medium rooster crowing.ogg](https://commons.wikimedia.org/wiki/File:Medium_rooster_crowing.ogg) | alys | Public domain |
| 9 | [Restaurant ambience.ogg](https://commons.wikimedia.org/wiki/File:Restaurant_ambience.ogg) | stephan | Public domain |
| 10 | [Sheep bleat.ogg](https://commons.wikimedia.org/wiki/File:Sheep_bleat.ogg) | Eviatar Bach | CC0 |
| 11 | [Sheep bleating.ogg](https://commons.wikimedia.org/wiki/File:Sheep_bleating.ogg) | earthcalling | Public domain |
| 13 | [Spring Peeper Frogs (Pseudacris crucifer) singing on night of April 21 of 2019 in North Pittston PA.ogg](https://commons.wikimedia.org/wiki/File:Spring_Peeper_Frogs_%28Pseudacris_crucifer%29_singing_on_night_of_April_21_of_2019_in_North_Pittston_PA.ogg) | JohnDziak | CC0 |
| 14 | [XC707075 - European Herring Gull - Larus argentatus.mp3](https://commons.wikimedia.org/wiki/File:XC707075_-_European_Herring_Gull_-_Larus_argentatus.mp3) | Sonothèque ADVL (via xeno-canto) | CC0 |

The numbers are the folders `cut.sh` reads (`dl/N/`). Numbers 5 and 12 were
fetched and not used:

- 5, [Dog.ogg](https://commons.wikimedia.org/wiki/File:Dog.ogg) (public
  domain): a steady 800 Hz whine runs under it.
- 12, Small rooster crowing.ogg: the server sent an error page instead.

## The clips

| Clip | Original | Part used (s) | High-pass | Notes |
|---|---|---|---|---|
| cow-1 | 4 | 0.17 to 1.22 | 90 Hz | a zebu's moo |
| cow-2 | 4 | 0.17 to 1.22 | 70 Hz | the same moo played at 0.78 speed: a bigger beast |
| sheep-1 to sheep-5 | 3 | 0.00, 4.85, 10.15, 19.10, 24.25 (1.05 to 1.45 long) | 150 Hz | five bleats across a quiet field |
| sheep-6, sheep-7 | 11 | 0.45 (1.25 long), 5.50 (1.70 long) | 160 Hz | a nearer flock |
| sheep-8 | 10 | all 0.48 | 150 Hz | |
| gull-1 to gull-3 | 6 | 0.00 (3.30), 6.55 (2.55), 10.80 (2.75) | 300 Hz | 22.05 kHz as recorded |
| gull-4 | 7 | all 5.70 | 300 Hz | 22.05 kHz as recorded |
| gull-5, gull-6 | 14 | 0.20 (4.30), 5.30 (5.10) | 400 Hz | herring gull |
| rooster-1 | 8 | 2.80 to 5.60 | 250 Hz | one crow |
| hens-1, hens-2 | 2 | 0.00 to 5.60, 5.50 to 11.10 | 250 Hz | |
| cafe-1 | 9 | 8 to 48 | 110 Hz | loop, 32 kHz |
| frogs-1 | 13 | 3 to 33 | 1400 Hz | loop, 32 kHz; only the frogs' band kept |
| tropical-1 to tropical-4 | 1 | 25, 55, 150, 345 (8 s each) | 250 Hz | toucans, both channels mixed, 32 kHz |
| rainforest-l, rainforest-r | 1 | 200 to 260 | 150 Hz | the bed: the left and right channels as two clips, 32 kHz |

Built in, they come to 2.2 MB, and 18 MB once decoded (16-bit).

## Made, not recorded

The following are synthesised in code, with no recording:

- the bike, the wind and your breathing;
- other riders, cars, water, surf, rain, bells and cowbells;
- insects, frogs croaking one by one, birdsong, a marmot, a tractor and a
  lawnmower;
- a dog barking and a crow cawing (`synth::Yap`).

No clean free recording of a dog or a crow could be had. Freesound's
robots rules shut out automated fetching. BigSoundBank (CC0) asks robots
not to fetch its sounds, and we respect that. To swap in real ones, you
could download CC0 recordings from BigSoundBank or Freesound by hand: a
crow, a dog, a robin, a skylark, cowbells and a European cow. Then add them
to this table and to `Clip` and `BUILTIN` in `src/clips.rs`.
