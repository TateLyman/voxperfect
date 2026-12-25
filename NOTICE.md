# Third-party material in ONDA

**Dance motion.** The steps in `assets/moves.bin` are derived from the AIST++ dataset annotations by
Google LLC, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). They were
resampled to 16 frames per beat, retargeted to ONDA's dancer and made to loop. AIST++ is built on
the AIST Dance Video Database: S. Tsuchida, S. Fukayama, M. Hamasaki and M. Goto, "AIST Dance Video
Database", ISMIR 2019; R. Li, S. Yang, D. A. Ross and A. Kanazawa, "AI Choreographer: Music
Conditioned 3D Dance Generation with AIST++", ICCV 2021. No video, music or likeness from the
database is included. The database has its own terms of use for its videos; have them checked before
selling ONDA.

**Body.** The dancer in `assets/dancer.bin` was sculpted over the MakeHuman base mesh, which is
released under CC0.

**Lettering.** Archivo by Omnibus-Type, SIL Open Font License 1.1, see `assets/archivo-OFL.txt`.

**Code.** ONDA links Rust libraries under the MIT and Apache 2.0 licenses, among them wgpu, naga,
windows-rs, glam, fontdue and the `vst3` bindings to the VST 3 API (MIT). The full list with
versions is in `Cargo.lock`.

VST is a trademark of Steinberg Media Technologies GmbH. FL Studio is a trademark of Image-Line NV.
ONDA is not made or endorsed by either.
