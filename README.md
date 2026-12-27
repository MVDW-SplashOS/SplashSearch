# SplashSearch

Finds files by their name, by the words in them, and by what can be seen in
pictures and films: `cat`, `hond op het strand`, `invoice 2026`. All of it on
this computer: nothing is sent anywhere. For the overview of SplashShell and
for SplashFiles.

```
splash-search red car        # the files, and for a film the moment
splash-search --scan         # look at what is new now
splash-search --watch        # the same, and go on with what changes (the service)
splash-search --forget       # delete the index
splash-search --status       # how far it is
splash-search --tags FILE    # what a picture shows, in words
splash-search --rescan PATH  # look again at a file or folder; without PATH at everything
```

## Scanning

A user service looks at every file in the home folder, or in the folders chosen
in Settings (`~/.config/splash-search/settings.json`, see
`client/src/settings.rs`), once and keeps what it
found in `~/.local/share/splash-search/index.db`; a file that moves is not
looked at again. It only gets processor time that nothing else wants. On a
battery films wait for the mains, and below 40 % everything does.

- **Documents** (`content.rs`): PDF, also scanned paper, Word, Excel,
  PowerPoint, OpenDocument, EPUB, RTF, web pages and plain text. Source code,
  settings and logs too; they come after the documents.
- **Pictures**: the text in them, by SplashOCR, and what they show: the whole
  picture and four parts of it, for what is small. Some 15 s for each.
- **Films** (`film.rs`): a moment every second, or every few in a long one, when
  something changed. Each new scene gets tags as a picture does. A long film goes on where it was after a restart.
- **Music**: title, artist, album.

Pictures and films in the folders for them, in Downloads and on the desktop go
before all others.

Not looked at: hidden files and folders, `node_modules` and other folders with
a `CACHEDIR.TAG`, other disks
(unless chosen), pictures in folders with a `.git`. A file named
`.nomedia` or `.trackerignore` closes a folder for it. What is said in a film is
not listened to.

### When a file is looked at again

`again.rs` decides, and `files` in the index keeps what it needs for that:

- its size or date changed;
- it was replaced by another one with the same size and date: its status
  changed, and what is at its beginning or end (`mark`). Other rights, a tag or
  another place are no reason;
- this program sees more in that kind of file now: other models, other words
  (`data/photo.txt`, `data/drawn.txt`), or a higher number in `HOW`. Each file keeps how it was
  looked at (`by`). The old results stay until it is its turn;
- somebody asks: `--rescan`.

What takes no model goes first: the names at once, then the words in documents
and the tags of music and films. Without the models (`models.txt`) that is all
there is, and pictures and films wait until they are there.

## What can be seen

Google's SigLIP 2 (so400m, 384 pixels; Apache-2.0), run by
[RTen](https://github.com/robertknight/rten), turns a picture and words, in
some hundred languages, into directions; they are close when the words are
about the picture. Any words will do. `models.txt` names the files,
`./fetch-models.sh` gets them into `models/` (3.4 GB).

The words go through a model that `data/text4.py` made smaller. The 8-bit one that
everybody uses loses most of what it knows of other languages than English.
Mean average precision on 160 photos of COCO, the whole photo at once, for 21 of
its things (and for all 80 in English: 0.86, before 0.85; those below 3 % of the
photo 0.69, before 0.62):

| | English | Dutch | German | French | size |
|---|---|---|---|---|---|
| SigLIP 2 base, 224 pixels, 8-bit words (before) | 0.88 | 0.59 | 0.80 | 0.68 | 283 MB |
| so400m, 384 pixels, 8-bit words | 0.87 | 0.57 | 0.75 | 0.61 | 711 MB |
| the same with all its numbers | 0.88 | 0.79 | 0.81 | 0.86 | 1416 MB |
| and by `text4.py` (this) | 0.88 | 0.80 | 0.82 | 0.84 | 608 MB |

`LIKE` in `query.rs` is where a picture counts as showing something.

### Tags

Tags are not made of that likeness: a picture always looks a little like many
words. Two models that were taught to name things say what is there, and the
direction of a picture decides which one is asked (`tags.rs`):

- **photos**: [RAM++](https://github.com/xinyu1205/recognize-anything)
  (Apache-2.0), 4585 words, each with a limit of its own (`data/photo.txt`);
- **drawings**, so anime, games, cartoons and paintings:
  [PixAI Tagger 1.0](https://huggingface.co/pixai-labs/pixai-tagger-v1.0)
  (Apache-2.0). It knows 8308 characters and 2460 series, until May 2026.
  `data/drawn.py` makes readable words of its numbers (`data/drawn.txt`), and
  leaves out everything for grown-ups;
- **screenshots and pages**: both, but of the second only who is on them.

All of 160 photos, 43 drawings and 22 screenshots were taken for what they are.

| on 60 photos | tags a photo | right, of the 80 kinds of COCO | clear things found |
|---|---|---|---|
| likeness to 10,772 words (before) | 211 | 0.49 | 0.94 |
| RAM++ (this) | 16 | 0.88 | 0.85 |

Of 28 popular characters, on pictures of 230 by 345, 23 got a name, and all 23
the right one.

A name can be typed in any order, and with long vowels or without them (`Gojo`,
`Gojou`). The models take 2.5 and 4.2 GB of memory while they work, one at a
time; on a computer with less than 2 GB more than that they are not used.

Tags somebody gives a file are in its extended attribute `user.xdg.tags`, as
other file managers do it: they move along with it, and the file stays as it is.

### Mistakes

For a word that is in no name and no tag, and in hardly any document, files are
found by the one it looks like most as well (`client/src/typo.rs`: up to two
letters wrong, missing, doubled or swapped), and the answer says so in `meant`.
Two only for a common thing that can be seen, one for a word of the files that is
there much more often: else words of other languages would be taken for mistakes.
What was typed is never left out.

## For apps

`client/` is `splash-search-client`, without GTK. It runs `splash-search
--serve` while somebody searches: the words are answered at once, what can be
seen some 0.1 s later, and small pictures when asked for. `seen_tags`, `own_tags`,
`add_tags` and `remove_tag` are for the tags of a file.

## Building and testing

```
./fetch-models.sh
cargo build --release
SPLASH_OCR_MODELS=../SplashOCR/models cargo test --release --workspace
```

`SPLASH_SEARCH` names another program for the apps, `SPLASH_SEARCH_MODELS`
another folder of models (`/usr/share/splash-search`). It needs ffmpeg, poppler
and SQLite with FTS5.
