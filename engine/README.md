# The engine with Teacake's fixes

`build.py` builds [APK Starter](https://github.com/Jimbambuli/apk-starter) from
its newest source with the changes in `patches/`, which make more apps work.
There is one folder for each part that they change:

- `android_translation_layer`: [Jimbambuli's Android Translation Layer](https://github.com/Jimbambuli/android_translation_layer)
- `art_standalone`: [Android's runtime for it](https://github.com/Jimbambuli/art_standalone)
- `bionic_translation`: [the part that loads apps' native code](https://github.com/Jimbambuli/bionic_translation)
- `apk-starter`: APK Starter itself

The patches have the licenses of the files that they change. Each says in its
first lines what it fixes. The app tests (`tests/apps`) use this build.
Path operations use [Clipper2](https://github.com/AngusJohnson/Clipper2) (Boost
license), which its patch contains.
