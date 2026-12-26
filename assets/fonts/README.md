# Bundled fonts

`studio-design` embeds these files in the app. Ubuntu Sans is the default UI
font, the same family the crossmx reader uses for its own interface. Inter can
be chosen instead at run time.

| File | Weight | Source |
| --- | --- | --- |
| `UbuntuSans-Regular.ttf` | 400 | [canonical/Ubuntu-Sans-fonts v1.006](https://github.com/canonical/Ubuntu-Sans-fonts/tree/v1.006), `fonts/ttf/` |
| `UbuntuSans-Medium.ttf` | 500 | same release, `fonts/ttf/` |
| `UbuntuSans-SemiBold.ttf` | 600 | same release, `fonts/ttf/` |
| `UbuntuSans-ExtraBold.ttf` | 800 | same release, `fonts/ttf/` |
| `Inter-Regular.ttf` | 400 | [rsms/inter v4.1](https://github.com/rsms/inter/releases/tag/v4.1), `Inter-4.1.zip`, `extras/ttf/` |
| `Inter-Medium.ttf` | 500 | same release |
| `Inter-SemiBold.ttf` | 600 | same release |
| `Inter-ExtraBold.ttf` | 800 | same release |

All files are unmodified upstream statics. The reader uses a SemiBold 650
instance, but its name table is the same as Regular's, so macOS merges it with
the other weights. Upstream ships SemiBold only at 600, so app titles use 600.

## Licences

- Ubuntu Sans: Copyright 2011, 2022, 2023 Canonical Ltd. Ubuntu Font Licence
  1.0, in [UFL.txt](UFL.txt).
- Inter: Copyright (c) 2016 The Inter Project Authors. SIL Open Font License
  1.1, in [OFL.txt](OFL.txt).

Both licences allow bundling the fonts with the app. Both texts are also
embedded in the app (`studio_design::fonts::LICENCES`).

## SHA-256

```
74f238be44ac5e2ad41021f0b4acc5ccc66f585d06c36b22931319d9751d50ea  UbuntuSans-Regular.ttf
178cd7158a886ffb4c5ded4fe548a9b9f8dbad6bfa327d8466974db1cc7933d0  UbuntuSans-Medium.ttf
b0930ffaa33588438a2f45fae3fdf779ec2c0ffd1b71ac4e9b80baf36734e13e  UbuntuSans-SemiBold.ttf
c65fc67616f0c44fdd1e0a06f8385e9ff7fa0e828bcfdadc15d21a1f5d3e2435  UbuntuSans-ExtraBold.ttf
40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82  Inter-Regular.ttf
97ad806f526e41546d46365bb3a393145f75b7b1568913db74549ad8b8dba872  Inter-Medium.ttf
78a843fade9d4612a5567302fb595b56976eb5fcebf4fea5a5912d638bafcde3  Inter-SemiBold.ttf
e6756ad5690b77606aa62249a7b420d9902d45cae4b0048a24911fd4324b0a22  Inter-ExtraBold.ttf
```
