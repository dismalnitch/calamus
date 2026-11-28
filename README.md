# calamus
A multimodal CRDT prose editor that uses mamre as its buffer. 

## On Apple platforms: CalamusKit

The repo is also a Swift package, CalamusKit (`Package.swift`, sources in `apple/`): the editor as a view for iPad (`UITextInput`) and the Mac (`NSTextInputClient`), and `CalamusField` to put it in SwiftUI. Postillae uses it.

Its views talk to Calamus through `calamus-ffi` (`ffi/`), a small crate that offers the editor in UTF-16 offsets and points, as platform text systems count. The package carries no compiled Rust: the host links `calamus-ffi` into its own Rust library, and must use the same revision of this repo for both, since the generated Swift checks the library when it starts.

After changing `ffi/`, regenerate the Swift and C declarations and commit them with the change:

```sh
scripts/bindings.sh
```
