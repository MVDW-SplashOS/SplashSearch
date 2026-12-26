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
  picture and four parts of it, for what is small.
- **Films** (`film.rs`): a moment every second, or every few in a long one, when
  something changed. A long film goes on where it was after a restart.
- **Music**: title, artist, album.

Not looked at: hidden files and folders, `node_modules` and other folders with
a `CACHEDIR.TAG`, other disks
(unless chosen), pictures in folders with a `.git`. A file named
`.nomedia` or `.trackerignore` closes a folder for it. What is said in a film is
not listened to.

What takes no model goes first: the names at once, then the words in documents
and the tags of music and films. Without the models (`models.txt`) that is all
there is, and pictures and films wait until they are there.

## What can be seen

Google's SigLIP 2 (base, 224 pixels; Apache-2.0), run by
[RTen](https://github.com/robertknight/rten), turns a picture and words, in
some hundred languages, into directions; they are close when the words are
about the picture. There is no list of tags: any words will do. `models.txt`
names the files, `./fetch-models.sh` gets them into `models/`.

Measured on 300 photos of COCO with its 80 kinds of objects, as mean average
precision:

| | objects over 3 % of the photo | smaller ones |
|---|---|---|
| 8-bit vision model (on 200 photos) | 0.66 | |
| 16-bit, the whole photo | 0.82 | 0.58 |
| 16-bit, with four parts (this) | 0.90 | 0.66 |

384 pixels instead of 224 made no difference. `LIKE` in `query.rs` is where a
picture counts as showing something.

## For apps

`client/` is `splash-search-client`, without GTK. It runs `splash-search
--serve` while somebody searches: the words are answered at once, what can be
seen some 0.1 s later, and small pictures when asked for.

## Building and testing

```
./fetch-models.sh
cargo build --release
SPLASH_OCR_MODELS=../SplashOCR/models cargo test --release --workspace
```

`SPLASH_SEARCH` names another program for the apps, `SPLASH_SEARCH_MODELS`
another folder of models (`/usr/share/splash-search`). It needs ffmpeg, poppler
and SQLite with FTS5.
