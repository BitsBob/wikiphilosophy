# wikiosophy

[Getting to Philosophy](https://en.wikipedia.org/wiki/Wikipedia:Getting_to_Philosophy)

```
$ wikiosophy black hole
  0. Black hole
  1. Astronomical body
  2. Universe
  3. Existence
  4. Reality
  5. Object (philosophy)
  6. Philosophy

Reached Philosophy in 6 hop(s).
```

## Download from AUR
`yay -S wikiosophy-bin`

## Usage

```
wikiosophy <thing to look up>
wikiosophy --target Science <thing>
wikiosophy --max-hops 100 <thing>
```

## Build

```
cargo build --release
./target/release/wikiosophy philosophy
```
