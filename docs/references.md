# References

Papers behind the terrain generator, and candidates for next steps.
The PDFs live in `papers/` (git-ignored: they are copyrighted). Download
them again from the links below.

## Streets and street networks

| Paper | Local copy | Used for |
|---|---|---|
| Chen, Esch, Wonka, Müller, Zhang. *Interactive Procedural Street Modeling*. ACM TOG 27(3), SIGGRAPH 2008. [PDF](https://web.engr.oregonstate.edu/~zhange/images/street_sig08.pdf) | `papers/chen2008-street-modeling/` | Tensor (frame) field that guides streets, with basis fields from districts, roads and rivers. Implemented in `tmz_terrain/src/street_grid.rs`. |
| Galin, Peytavie, Maréchal, Guérin. *Procedural Generation of Roads*. CGF 29(2), Eurographics 2010. [PDF](https://perso.liris.cnrs.fr/egalin/Articles/2010-roads.pdf) | `papers/galin2010-roads/` | Roads as weighted anisotropic shortest paths over slope, water and forest. Candidate for country roads. |
| Galin, Peytavie, Guérin, Beneš. *Authoring Hierarchical Road Networks*. CGF 30(7), Pacific Graphics 2011. [PDF](https://www.cs.purdue.edu/homes/bbenes/papers/Galin11CGF.pdf) | `papers/galin2011-road-networks/` | Highways, primary and secondary roads connecting settlements. |

## Land use and density

| Paper | Local copy | Used for |
|---|---|---|
| Lechner, Watson et al. *Procedural Modeling of Urban Land Use*. Northwestern TR 2007; arXiv 2510.15877 (2025). [arXiv](https://arxiv.org/abs/2510.15877), [TR](https://ccl.northwestern.edu/papers/2006/TR-2007-33.pdf) | `papers/lechner2025-land-use/`, `papers/lechner2007-land-use-tr/` (same paper) | Land-use simulation with smooth transitions between uses. Motivated the density gradient in `generate.rs`. |
| Lechner, Watson. *Procedural City Modeling*. arXiv 2507.18899. [PDF](https://arxiv.org/pdf/2507.18899) | `papers/lechner2025-city-modeling/` | Land use and building distribution. |
| de Ridder. *Simulating Urban Area Development for Semantic Game Worlds*. MSc thesis, TU Delft, 2012. [PDF](https://repository.tudelft.nl/file/File_869cdf34-a987-4836-8a6c-b7f22154c8ab) | `papers/deridder2012-urban-development-thesis/` | Urban growth simulation for game worlds. |
| Groenewegen, Smelik, de Kraker, Bidarra. *Procedural City Layout Generation Based on Urban Land Use Models*. Eurographics 2009 short paper; MSc thesis, TU Delft. [Thesis PDF](https://graphics.tudelft.nl/Publications-new/2009/Gro09/Thesis-SGroenewegen-lowres.pdf) | not downloaded (server unreachable) | District placement from classic land-use models. |

## Blocks, parcels and buildings

| Paper | Local copy | Used for |
|---|---|---|
| Vanegas, Kelly, Weber, Halatsch, Aliaga, Müller. *Procedural Generation of Parcels in Urban Modeling*. CGF 31(2), Eurographics 2012. [PDF](https://www.cs.purdue.edu/cgvlab/papers/aliaga/eg2012.pdf) | `papers/vanegas2012-parcels/` | Buildings as rectangles lined up with their street (oriented bounding boxes) in `tmz_terrain/src/massing.rs`; fields split recursively along their long side in `generate.rs`. Straight-skeleton parcels are a candidate. |
| Emilien, Bernhardt, Peytavie, Cani, Galin. *Procedural Generation of Villages on Arbitrary Terrains*. The Visual Computer 28, 2012. [PDF](https://perso.liris.cnrs.fr/egalin/Articles/2012-villages.pdf) | `papers/emilien2012-villages/` | Village growth from interest maps, anisotropic land division, houses adapted to slope. |
| Wonka, Wimmer, Sillion, Ribarsky. *Instant Architecture*. ACM TOG 22(3), SIGGRAPH 2003. [PDF](https://www.cg.tuwien.ac.at/research/vr/instantarchitecture/instant_architecture.pdf) | `papers/wonka2003-instant-architecture/` | Split grammars: a small rule set per style for mass, floors and window bays in `massing.rs`. |
| Müller, Wonka, Haegler, Ulmer, Van Gool. *Procedural Modeling of Buildings*. ACM TOG 25(3), SIGGRAPH 2006. [ACM](https://doi.org/10.1145/1141911.1141931) | not downloaded (ACM blocks scripts; open access in a browser) | CGA shape grammar: mass models, roofs, facades. |
| Kelly, Wonka. *Interactive Architectural Modeling with Procedural Extrusions*. ACM TOG 30(2), 2011. [PDF](https://eprints.gla.ac.uk/48707/1/48707.pdf) | `papers/kelly2011-procedural-extrusions/` | Hipped and gabled roofs: on rectangles, the straight skeleton in closed form (`massing.rs`). The general skeleton, for non-rectangular footprints and mansards, is a candidate. |
| He, Aliaga. *GlobalMapper: Arbitrary-Shaped Urban Layout Generation*. ICCV 2023. [arXiv](https://arxiv.org/abs/2307.09693) | `papers/he2023-globalmapper/` | Learned building layouts inside blocks. Reference only: needs training data, not deterministic. |

## Countryside and fields

| Paper | Local copy | Used for |
|---|---|---|
| Xiao, Jiang et al. *Large Scale Farm Scene Modeling from Remote Sensing Imagery*. ACM TOG (SIGGRAPH Asia) 2024. [PDF](https://graphics.cs.uh.edu/wp-content/papers/2024/2024-TOG-SIGA-FarmSceneModeling.pdf) | `papers/farm2024-farm-scene-modeling/` | Hierarchical farm layouts, field shapes, crop rows. Informed the field layout and furrows in `generate.rs` and `terrain.wesl`. |
| *PROMORE: A Procedural Modeler of Virtual Rural Environments*. IEEE Access 13, 2025 (CC BY 4.0). [DOI](https://doi.org/10.1109/ACCESS.2025.3548513) | not downloaded (host shows a bot check; open access in a browser) | Voronoi-based rural parcels, then roads, then parcel roles (vineyard, forest, settlement). |
