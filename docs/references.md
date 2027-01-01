# Papers and documents

What this crate and WCSLIB implement is defined in these documents. All links
were checked on 1 January 2027. Some publishers' pages refuse automatic requests
and may ask a browser for a check first. The arXiv links have the same papers.

| Document | Authors, year | Defines | Links |
| --- | --- | --- | --- |
| FITS Standard 4.0 | IAU FITS Working Group, 2016, edited 2018 | Headers, WCS keywords and their rules | [PDF](https://fits.gsfc.nasa.gov/standard40/fits_standard40aa-le.pdf), [versions](https://fits.gsfc.nasa.gov/fits_standard.html) |
| Paper I, world coordinates | Greisen & Calabretta, 2002 | Linear step, keywords, alternate descriptions | [DOI](https://doi.org/10.1051/0004-6361:20021326), [ADS](https://ui.adsabs.harvard.edu/abs/2002A%26A...395.1061G/abstract), [arXiv](https://arxiv.org/abs/astro-ph/0207407) |
| Paper II, celestial coordinates | Calabretta & Greisen, 2002 | Projections and rotation on the sphere | [DOI](https://doi.org/10.1051/0004-6361:20021327), [ADS](https://ui.adsabs.harvard.edu/abs/2002A%26A...395.1077C/abstract), [arXiv](https://arxiv.org/abs/astro-ph/0207413) |
| Paper III, spectral coordinates | Greisen, Calabretta, Valdes & Allen, 2006 | Spectral, logarithmic and table axes | [DOI](https://doi.org/10.1051/0004-6361:20053818), [ADS](https://ui.adsabs.harvard.edu/abs/2006A%26A...446..747G/abstract), [arXiv](https://arxiv.org/abs/astro-ph/0507293) |
| Time coordinates | Rots et al., 2015 | Time axes, scales, reference times | [DOI](https://doi.org/10.1051/0004-6361/201424653), [ADS](https://ui.adsabs.harvard.edu/abs/2015A%26A...574A..36R/abstract), [arXiv](https://arxiv.org/abs/1409.7583) |
| Errata of Papers I to III | Calabretta & Greisen, 2013 | Corrections to `LONPOLE`, QSC and the translation of GLS to SFL | [PDF](https://www.atnf.csiro.au/computing/software/wcs/errata_20130921.pdf) |
| HEALPix paper | Calabretta & Roukema, 2007 | Projection HPX | [DOI](https://doi.org/10.1111/j.1365-2966.2007.12297.x), [ADS](https://ui.adsabs.harvard.edu/abs/2007MNRAS.381..865C/abstract), [arXiv](https://arxiv.org/abs/astro-ph/0412607), an earlier version |
| XPH paper | Calabretta & Lowe, 2013 | Projection XPH, HEALPix around a pole | [DOI](https://doi.org/10.1017/pasa.2013.30), [arXiv](https://arxiv.org/abs/1308.6647) |
| Draft distortion paper | Calabretta et al., draft of 2004 | `CPDISja`, `CQDISia`, Polynomial, DSS plates | [PDF](https://www.atnf.csiro.au/computing/software/wcs/dcs_20040422.pdf) |
| SIP | Shupe et al., 2005; Shupe & Hook, 2008 | Polynomial distortion before the matrix | [Registry](https://fits.gsfc.nasa.gov/registry/sip.html), [definition](https://fits.gsfc.nasa.gov/registry/sip/SIP_distortion_v1_0.pdf), [paper](https://www.aspbooks.org/publications/347/491.pdf) |
| TPV | Valdes, 2011 | TAN with polynomial in `PVi_m` | [Registry](https://fits.gsfc.nasa.gov/registry/tpvwcs.html), [definition](https://fits.gsfc.nasa.gov/registry/tpvwcs/tpv.html) |
| TNX | IRAF, NOAO | TAN with surface in `WATi_nnn` | [Registry](https://fits.gsfc.nasa.gov/registry/tnx.html), [definition](https://fits.gsfc.nasa.gov/registry/tnx/tnxdoc.html) |
| ZPX | IRAF, NOAO | ZPN with surface in `WATi_nnn` | [Registry](https://fits.gsfc.nasa.gov/registry/zpxwcs.html), [definition](https://fits.gsfc.nasa.gov/registry/zpxwcs/zpx.html) |
| WCSLIB manual | Calabretta | The C functions and structs | [HTML](https://www.atnf.csiro.au/computing/software/wcs/wcslib/), [PDF](https://www.atnf.csiro.au/computing/software/wcs/wcslib.pdf) |

The distortion draft was never published as a paper. SIP, TPV, TNX and ZPX are
registered conventions, not part of the FITS Standard.
