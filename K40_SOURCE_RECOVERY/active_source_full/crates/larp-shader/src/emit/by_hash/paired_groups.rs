// The entries of `by_hash::PAIRED_GROUPS`: data only, read by the code there (which says what
// an entry means); not part of the translator's identity (`crate::sources`): each
// program's cache key takes what applies to it (`crate::emit::rules_for`).
//
// acontese-amdlegacy: console compute programs of one 32-thread group run two groups to a
// host group of 64 threads on a host whose waves are all 64 lanes (`lower::pair_groups_enabled`
// for all of them at once broke the picture, 2026-12-11 r58; here one family at a time).
//
// Empty: the CS_Gather_Classified_<N> family paired broke the picture too (r74, variant 18
// alone: coloured blocks in the water's reflection; r75, the 15 of 32 variants that pair:
// white, then green, over the whole screen). The fault is in the paired form of these
// programs or in their dispatch, not elsewhere; not found.
&[]
