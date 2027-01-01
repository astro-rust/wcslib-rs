"""A reference evaluation of the FITS WCS papers, independent of WCSLIB.

Read this file with the papers beside it. The comments give section and equation
numbers, `docs/references.md` has the links. All angles are in degrees.

The papers define the projections from the sphere to the plane, and that is the
only direction written here. A test point starts as native coordinates:

    native (phi, theta) --rotation-->   celestial longitude and latitude
    native (phi, theta) --projection--> plane (x, y) --solve--> pixel

The pixel is the solution of `intermediate(pixel) = (x, y)`, where `intermediate`
is the linear step with the distortions, again as the papers write it. So no
formula is inverted by hand, and both ends of a WCS are known for the point.
"""

import itertools
import math
import re
from math import atan2, copysign, exp, floor, hypot, log, pi, radians, sqrt
from pathlib import Path

import numpy as np

R0 = 180 / pi
C = 299792458.0


def sin(angle: float) -> float:
    return math.sin(radians(angle))


def cos(angle: float) -> float:
    return math.cos(radians(angle))


def tan(angle: float) -> float:
    return math.tan(radians(angle))


def arg(x: float, y: float) -> float:
    """The angle of the vector (x, y), as Paper II defines arg()."""
    return atan2(y, x) * R0


# ---------------------------------------------------------------- the header


class Header:
    """The cards `KEYWORD = value / comment` of a file with one card per line."""

    def __init__(self, path: Path) -> None:
        self.values: dict[str, float | str] = {}
        self.records: dict[str, dict[str, float]] = {}  # DPj and DQi
        self.title = ""
        for line in path.read_text(encoding="ascii").splitlines():
            if line.startswith("COMMENT"):
                self.title = self.title or line[8:].strip()
            if line[8:10] != "= ":
                continue
            keyword, text = line[:8].rstrip(), line[10:].strip()
            if not text.startswith("'"):
                self.values[keyword] = float(text.split("/")[0])
                continue
            value = text[1 : text.index("'", 1)]
            if re.fullmatch(r"D[PQ]\d", keyword):
                field, number = value.split(": ")
                self.records.setdefault(keyword, {})[field] = float(number)
            else:
                self.values[keyword] = value

    def number(self, keyword: str, default: float = 0.0) -> float:
        return float(self.values.get(keyword, default))

    def text(self, keyword: str) -> str:
        return str(self.values.get(keyword, ""))

    def parameters(self, axis: int) -> dict[int, float]:
        """PVi_m of one axis."""
        prefix = f"PV{axis}_"
        return {
            int(key.removeprefix(prefix)): float(value)
            for key, value in self.values.items()
            if key.startswith(prefix)
        }


# ------------------------------------- projections: Paper II, section 5


def zenithal(code: str, p: dict[int, float], phi: float, theta: float):
    """Section 5.1."""
    if code == "AZP":  # 5.1.1, equations 20 to 22
        mu, gamma = p.get(1, 0.0), p.get(2, 0.0)
        r = R0 * (mu + 1) * cos(theta)
        r /= (mu + sin(theta)) + cos(theta) * cos(phi) * tan(gamma)
        return r * sin(phi), -r * cos(phi) / cos(gamma)
    if code == "SZP":  # 5.1.2, equations 36, 37 and 45 to 47
        mu, phi_c, theta_c = p.get(1, 0.0), p.get(2, 0.0), p.get(3, 90.0)
        xp = -mu * cos(theta_c) * sin(phi_c)
        yp = mu * cos(theta_c) * cos(phi_c)
        zp = mu * sin(theta_c) + 1
        s = 1 - sin(theta)
        x = R0 * (zp * cos(theta) * sin(phi) - xp * s) / (zp - s)
        y = -R0 * (zp * cos(theta) * cos(phi) + yp * s) / (zp - s)
        return x, y
    if code == "SIN":  # 5.1.5, equations 61 and 62
        xi, eta = p.get(1, 0.0), p.get(2, 0.0)
        s = 1 - sin(theta)
        x = R0 * (cos(theta) * sin(phi) + xi * s)
        y = -R0 * (cos(theta) * cos(phi) - eta * s)
        return x, y

    z = 90 - theta
    if code == "TAN":  # 5.1.3, equation 54
        r = R0 * cos(theta) / sin(theta)
    elif code == "STG":  # 5.1.4, equation 56
        r = 2 * R0 * tan(z / 2)
    elif code == "ARC":  # 5.1.6, equation 67
        r = z
    elif code == "ZPN":  # 5.1.7, equation 68
        r = R0 * sum(pm * radians(z) ** m for m, pm in p.items())
    elif code == "ZEA":  # 5.1.8, equation 69
        r = 2 * R0 * sin(z / 2)
    elif code == "AIR":  # 5.1.9, equation 71
        xi, xi_b = z / 2, (90 - p.get(1, 90.0)) / 2
        b = log(cos(xi_b)) / tan(xi_b) ** 2 if xi_b else -0.5
        r = -2 * R0 * (log(cos(xi)) / tan(xi) + b * tan(xi))
    else:
        raise ValueError(f"projection {code}")
    return r * sin(phi), -r * cos(phi)  # equations 12 and 13


def cylindrical(code: str, p: dict[int, float], phi: float, theta: float):
    """Sections 5.2 and 5.3."""
    if code == "CYP":  # 5.2.1, equations 74 and 75
        mu, lam = p.get(1, 1.0), p.get(2, 1.0)
        return lam * phi, R0 * (mu + lam) / (mu + cos(theta)) * sin(theta)
    if code == "CEA":  # 5.2.2, equations 79 and 80
        return phi, R0 * sin(theta) / p.get(1, 1.0)
    if code == "CAR":  # 5.2.3, equations 83 and 84
        return phi, theta
    if code == "MER":  # 5.2.4, equations 86 and 87
        return phi, R0 * log(tan((90 + theta) / 2))
    if code == "SFL":  # 5.3.1, equations 90 and 91
        return phi * cos(theta), theta
    if code == "PAR":  # 5.3.2, equations 94 and 95
        return phi * (2 * cos(2 * theta / 3) - 1), 180 * sin(theta / 3)
    if code == "MOL":  # 5.3.3, equations 98 to 100
        # 2 gamma + sin(2 gamma) = pi sin(theta), by bisection.
        low, high = -pi / 2, pi / 2
        for _ in range(60):
            gamma = (low + high) / 2
            if 2 * gamma + math.sin(2 * gamma) < pi * sin(theta):
                low = gamma
            else:
                high = gamma
        x = 2 * sqrt(2) / pi * phi * math.cos(gamma)
        return x, sqrt(2) * R0 * math.sin(gamma)
    if code == "AIT":  # 5.3.4, equations 103 to 105
        gamma = R0 * sqrt(2 / (1 + cos(theta) * cos(phi / 2)))
        return 2 * gamma * cos(theta) * sin(phi / 2), gamma * sin(theta)
    raise ValueError(f"projection {code}")


def conic(code: str, p: dict[int, float], phi: float, theta: float):
    """Section 5.4, with theta_a = PVi_1 and eta = PVi_2."""
    theta_a, eta = p[1], p.get(2, 0.0)
    theta_1, theta_2 = theta_a - eta, theta_a + eta  # equations 119 and 120
    if code == "COP":  # 5.4.1, equations 121 to 123
        c = sin(theta_a)
        y0 = R0 * cos(eta) / tan(theta_a)
        r = y0 - R0 * cos(eta) * tan(theta - theta_a)
    elif code == "COE":  # 5.4.2, equations 125 to 128
        gamma = sin(theta_1) + sin(theta_2)
        c = gamma / 2
        k = 1 + sin(theta_1) * sin(theta_2)
        r = R0 * 2 / gamma * sqrt(k - gamma * sin(theta))
        y0 = R0 * 2 / gamma * sqrt(k - gamma * sin(theta_a))
    elif code == "COD":  # 5.4.3, equations 130 to 137
        if eta:
            c = R0 * sin(theta_a) * sin(eta) / eta
            y0 = eta / tan(eta) / tan(theta_a)
        else:
            c = sin(theta_a)
            y0 = R0 / tan(theta_a)
        r = theta_a - theta + y0
    elif code == "COO":  # 5.4.4, equations 139 to 142
        t1, t2 = tan((90 - theta_1) / 2), tan((90 - theta_2) / 2)
        c = log(cos(theta_2) / cos(theta_1)) / log(t2 / t1) if eta else sin(theta_a)
        psi = R0 * cos(theta_1) / (c * t1**c)
        r = psi * tan((90 - theta) / 2) ** c
        y0 = psi * tan((90 - theta_a) / 2) ** c
    else:
        raise ValueError(f"projection {code}")
    return r * sin(c * phi), y0 - r * cos(c * phi)  # equations 114 and 115


def polyconic(code: str, p: dict[int, float], phi: float, theta: float):
    """Section 5.5."""
    if code == "BON":  # 5.5.1, equations 146 to 150
        y0 = R0 / tan(p[1]) + p[1]
        r = y0 - theta
        a = R0 * phi * cos(theta) / r
        return r * sin(a), y0 - r * cos(a)
    # PCO: 5.5.2, equations 155 and 156
    a = phi * sin(theta)
    cot = cos(theta) / sin(theta)
    return R0 * cot * sin(a), theta + R0 * cot * (1 - cos(a))


def quad_cube(code: str, phi: float, theta: float):
    """Section 5.6, with faces 2, 3 and 4 to the left of face 1 (x > 0)."""
    l, m, n = cos(theta) * cos(phi), cos(theta) * sin(phi), sin(theta)
    faces = (  # Table 3: xi, eta, zeta, phi_c, theta_c
        (m, -l, n, 0, 90),
        (m, n, l, 0, 0),
        (-l, n, m, 90, 0),
        (-m, n, -l, 180, 0),
        (l, n, -m, 270, 0),
        (m, l, -n, 0, -90),
    )
    xi, eta, zeta, phi_c, theta_c = max(faces, key=lambda face: face[2])
    if code == "TSC":  # 5.6.1, equations 161 to 164
        return phi_c + 45 * xi / zeta, theta_c + 45 * eta / zeta
    # QSC: 5.6.3, equations 176 to 178, with S as corrected in the errata, 2.9
    swap = abs(xi) <= abs(eta)
    omega = xi / eta if swap else eta / xi
    sign = 1 if xi > abs(eta) or eta >= abs(xi) else -1
    u = 45 * sign * sqrt((1 - zeta) / (1 - 1 / sqrt(2 + omega**2)))
    v = u / 15 * R0 * (math.atan(omega) - math.asin(omega / sqrt(2 * (1 + omega**2))))
    return (phi_c + v, theta_c + u) if swap else (phi_c + u, theta_c + v)


def healpix(code: str, p: dict[int, float], phi: float, theta: float):
    """HPX with K = 3 (preprint of the HEALPix paper), XPH (Calabretta & Lowe 2013)."""
    sigma = sqrt(3 * (1 - abs(sin(theta))))
    equatorial = abs(sin(theta)) <= 2 / 3
    if code == "HPX":
        h = p.get(1, 4.0)
        if p.get(2, 3.0) != 3:
            raise ValueError("HPX with K other than 3")
        if equatorial:  # equations 16 and 17
            return phi, 270 / h * sin(theta)
        # equations 18 to 21
        phi_c = (2 * floor((phi + 180) * h / 360) + 1) * 180 / h - 180
        y = copysign(180 / h * (2 - sigma), theta)
        return phi_c + (phi - phi_c) * sigma, y
    # XPH, equations 2 to 9
    psi = (phi + 180) % 90
    if equatorial:
        xi, eta = psi, 67.5 * sin(theta)
    else:
        xi, eta = 45 + (psi - 45) * sigma, copysign(90 - 45 * sigma, theta)
    xi, eta = xi - 45, eta - 90
    x, y = (
        (-xi + eta, -xi - eta),
        (xi + eta, -xi + eta),
        (xi - eta, xi + eta),
        (-xi - eta, xi - eta),
    )[floor((phi + 180) / 90)]
    return x / sqrt(2), y / sqrt(2)


ZENITHAL = ("AZP", "SZP", "TAN", "STG", "SIN", "ARC", "ZPN", "ZEA", "AIR")
CONIC = ("COP", "COE", "COD", "COO")


def project(code: str, p: dict[int, float], phi: float, theta: float):
    """Native coordinates to the plane of projection."""
    if code in ZENITHAL:
        return zenithal(code, p, phi, theta)
    if code in CONIC:
        return conic(code, p, phi, theta)
    if code in ("BON", "PCO"):
        return polyconic(code, p, phi, theta)
    if code in ("TSC", "QSC"):
        return quad_cube(code, phi, theta)
    if code in ("HPX", "XPH"):
        return healpix(code, p, phi, theta)
    return cylindrical(code, p, phi, theta)


# ------------------------- rotation on the sphere: Paper II, section 2


def celestial_pole(alpha_0, delta_0, phi_0, theta_0, phi_p, latpole):
    """(alpha_p, delta_p) for a reference point (phi_0, theta_0), section 2.4."""
    if theta_0 == 90:  # section 2.3
        return alpha_0, delta_0
    dphi = phi_p - phi_0
    # Equation 8, rules 3 to 5
    first = arg(cos(theta_0) * cos(dphi), sin(theta_0))
    second = R0 * math.acos(sin(delta_0) / sqrt(1 - (cos(theta_0) * sin(dphi)) ** 2))
    solutions = [(d + 180) % 360 - 180 for d in (first + second, first - second)]
    valid = [d for d in solutions if abs(d) <= 90]
    if not valid:
        raise ValueError("no native pole for this reference point")
    delta_p = min(valid, key=lambda d: abs(d - latpole))
    if abs(delta_0) == 90:  # rule 1
        return alpha_0, delta_p
    if 90 - abs(delta_p) < 1e-10:  # rule 2, the native pole is a celestial pole
        return alpha_0 + (dphi - 180 if delta_p > 0 else -dphi), delta_p
    # Equations 9 and 10
    y = sin(dphi) * cos(theta_0) / cos(delta_0)
    x = (sin(theta_0) - sin(delta_p) * sin(delta_0)) / (cos(delta_p) * cos(delta_0))
    return alpha_0 - arg(x, y), delta_p


def rotate(phi, theta, alpha_p, delta_p, phi_p):
    """Native to celestial coordinates, equation 2."""
    dphi = phi - phi_p
    x = sin(theta) * cos(delta_p) - cos(theta) * sin(delta_p) * cos(dphi)
    y = -cos(theta) * sin(dphi)
    z = sin(theta) * sin(delta_p) + cos(theta) * cos(delta_p) * cos(dphi)
    # arctan(z / hypot(x, y)) is arcsin(z), and exact near the poles too.
    return (alpha_p + arg(x, y)) % 360, arg(hypot(x, y), z)


# ---------------------------------------------------------- distortions


def polynomial(record: dict[str, float], values) -> float:
    """`Polynomial` of the draft distortion paper, 3.1, without auxiliary variables."""
    count = int(record["NAXES"])
    variables = []
    for k in range(1, count + 1):  # 2.5.1 and 2.5.2
        value = values[int(record.get(f"AXIS.{k}", k)) - 1]
        offset, scale = record.get(f"OFFSET.{k}", 0.0), record.get(f"SCALE.{k}", 1.0)
        variables.append((value - offset) * scale)
    total = 0.0
    for m in range(1, int(record["NTERMS"]) + 1):  # equation 12
        term = record.get(f"TERM.{m}.COEFF", 1.0)
        for k, value in enumerate(variables, 1):
            term *= value ** record.get(f"TERM.{m}.VAR.{k}", 0.0)
        total += term
    return total


def sip(header: Header, letter: str, u: float, v: float) -> float:
    """f(u, v) from A_p_q or g(u, v) from B_p_q, equations 2 and 3 of the SIP paper."""
    return sum(
        float(value) * u ** int(key[2]) * v ** int(key[4])
        for key, value in header.values.items()
        if re.fullmatch(rf"{letter}_\d_\d", key)
    )


def tpv(p: dict[int, float], x: float, y: float) -> float:
    """The TPV polynomial. Degree by degree x^d, x^(d-1) y, ..., y^d, and after
    each odd degree r^d. PVi_1 has the default 1."""
    terms = [1.0]
    for degree in range(1, 8):
        terms += [x ** (degree - k) * y**k for k in range(degree + 1)]
        if degree % 2:
            terms.append(hypot(x, y) ** degree)
    return sum(value * terms[m] for m, value in ({1: 1.0} | p).items())


def iraf_surface(header: Header, axis: int) -> tuple[dict[int, float], list[float]]:
    """projpN, and the numbers of lngcor or latcor, in the WATi_nnn cards."""
    keys = sorted(key for key in header.values if key.startswith(f"WAT{axis}_"))
    text = "".join(header.text(key).ljust(68) for key in keys)
    projp = {int(m): float(v) for m, v in re.findall(r"projp(\d)=(\S+)", text)}
    numbers = text.split('"')[1].split()
    return projp, [float(number) for number in numbers]


def tnx(surface: list[float], x: float, y: float) -> float:
    """lngcor or latcor of TNX and ZPX."""
    kind, x_order, y_order, cross = (int(v) for v in surface[:4])
    x_min, x_max, y_min, y_max = surface[4:8]

    def basis(value: float, low: float, high: float, order: int) -> list[float]:
        if kind == 3:
            return [value**k for k in range(order)]
        t = (2 * value - (high + low)) / (high - low)
        p = [1.0, t]
        for k in range(1, order):
            if kind == 1:  # Chebyshev
                p.append(2 * t * p[k] - p[k - 1])
            else:  # Legendre
                p.append(((2 * k + 1) * t * p[k] - k * p[k - 1]) / (k + 1))
        return p

    px, py = basis(x, x_min, x_max, x_order), basis(y, y_min, y_max, y_order)
    powers = [
        (m, n)
        for n in range(y_order)
        for m in range(x_order)
        if cross == 1
        or (cross == 0 and (m == 0 or n == 0))
        or (cross == 2 and m + n < max(x_order, y_order))
    ]
    return sum(c * px[m] * py[n] for c, (m, n) in zip(surface[8:], powers, strict=True))


def dss(header: Header, pixel) -> tuple[float, float]:
    """The plate solution of the Digitized Sky Survey, draft paper, 5.2."""
    # The first pixel of the plate has P = 1.5 there and p = 1 in FITS.
    p1 = header.number("CNPIX1") + pixel[0] - 0.5
    p2 = header.number("CNPIX2") + pixel[1] - 0.5
    x = (header.number("PPO3") - header.number("XPIXELSZ") * p1) / 1000  # 27
    y = (header.number("YPIXELSZ") * p2 - header.number("PPO6")) / 1000  # 28
    rr = x * x + y * y

    def solution(name: str, x: float, y: float) -> float:  # equations 29 and 30
        terms = (x, y, 1, x * x, x * y, y * y, rr)
        terms += (x**3, x * x * y, x * y * y, y**3, x * rr, x * rr**2)
        return sum(
            header.number(f"{name}{m}") * term for m, term in enumerate(terms, 1)
        )

    return solution("AMDX", x, y) / 3600, solution("AMDY", y, x) / 3600


# ------------------------------------------- spectral axes: Paper III

# Every quantity as a function of the frequency, its inverse and its derivative:
# equations 6 to 41. F, W and V are the basic ones, V relativistic.


def spectral_quantity(name: str, rest: float):
    if name in ("F", "FREQ"):
        return (lambda f: f), (lambda s: s), (lambda f: 1.0)
    if name in ("W", "WAVE"):
        return (lambda f: C / f), (lambda s: C / s), (lambda f: -C / f**2)
    if name == "VRAD":
        return (
            (lambda f: C * (1 - f / rest)),
            (lambda s: rest * (1 - s / C)),
            (lambda f: -C / rest),
        )
    if name == "VOPT":
        return (
            (lambda f: C * (rest / f - 1)),
            (lambda s: rest / (1 + s / C)),
            (lambda f: -C * rest / f**2),
        )
    if name in ("V", "VELO"):
        return (
            (lambda f: C * (rest**2 - f**2) / (rest**2 + f**2)),
            (lambda s: rest * sqrt((1 - s / C) / (1 + s / C))),
            (lambda f: -4 * C * rest**2 * f / (rest**2 + f**2) ** 2),
        )
    raise ValueError(f"spectral type {name}")


def spectral(ctype: str, rest: float, reference: float, w: float) -> float:
    """S(w) for an axis that is linear in X, for example `WAVE-F2W`, section 3.4."""
    s_of, s_inverse, s_slope = spectral_quantity(ctype[:4], rest)
    x_of, x_inverse, x_slope = spectral_quantity(ctype[5], rest)
    f = s_inverse(reference)
    x = x_of(f) + w * x_slope(f) / s_slope(f)  # equations 42 and 45
    return s_of(x_inverse(x))


# ------------------------------------------------------------- the chain


class Reference:
    """The WCS of a header, evaluated from the papers."""

    def __init__(self, header: Header) -> None:
        self.header = header
        self.is_dss = "PPO3" in header.values
        keys = [
            re.fullmatch(r"(?:CTYPE|CRPIX|CDELT)(\d)", key) for key in header.values
        ]
        self.naxis = max([2 * self.is_dss, *(int(key[1]) for key in keys if key)])
        axes = range(1, self.naxis + 1)
        self.ctype = [header.text(f"CTYPE{i}") for i in axes]
        if self.is_dss:
            self.ctype = ["RA---TAN", "DEC--TAN"]
        self.crval = [header.number(f"CRVAL{i}") for i in axes]
        self.linear()
        self.celestial()
        distorted = r"-SIP|-TPV|-TNX|-ZPX|Polynomial"
        text = " ".join(str(value) for value in header.values.values())
        self.distorted = self.is_dss or bool(re.search(distorted, text))

    def linear(self) -> None:
        """Paper I, 2.1: PCi_j with CDELTi, or CDi_j; Paper II, 6.1: CROTAi."""
        header, axes = self.header, range(1, self.naxis + 1)
        self.crpix = np.array([header.number(f"CRPIX{j}") for j in axes])
        self.cdelt = np.array([header.number(f"CDELT{i}", 1.0) for i in axes])
        kind = "CD" if any(key.startswith("CD1_") for key in header.values) else "PC"
        self.matrix = np.array(
            [
                [header.number(f"{kind}{i}_{j}", kind == "PC" and i == j) for j in axes]
                for i in axes
            ]
        )
        if "CROTA2" in header.values:  # equation 186, latitude on axis 2
            rho, (d1, d2) = header.number("CROTA2"), self.cdelt[:2]
            self.matrix[:2, :2] = (
                (cos(rho), -sin(rho) * d2 / d1),
                (sin(rho) * d1 / d2, cos(rho)),
            )

    def celestial(self) -> None:
        """Find the celestial axes and set up their projection and rotation."""
        longitude = [i for i, t in enumerate(self.ctype) if re.match(r"RA---|.LON-", t)]
        self.sky: tuple[int, int] | None = None
        if not longitude:
            return
        header, lng = self.header, longitude[0]
        (lat,) = (i for i, t in enumerate(self.ctype) if re.match(r"DEC--|.LAT-", t))
        self.sky = lng, lat
        self.code = self.ctype[lng][5:8]
        pv_lng, self.pv = header.parameters(lng + 1), header.parameters(lat + 1)
        self.correct = lambda x, y: (x, y)
        if self.code == "TPV":
            a, b = pv_lng, self.pv
            self.correct = lambda x, y: (tpv(a, x, y), tpv(b, y, x))
            self.code, self.pv, pv_lng = "TAN", {}, {}
        elif self.code in ("TNX", "ZPX"):
            (self.pv, a), (_, b) = iraf_surface(header, 1), iraf_surface(header, 2)
            self.correct = lambda x, y: (x + tnx(a, x, y), y + tnx(b, x, y))
            self.code = {"TNX": "TAN", "ZPX": "ZPN"}[self.code]

        alpha_0, delta_0 = self.crval[lng], self.crval[lat]
        if self.is_dss:
            h, m, s = (header.number(f"PLTRA{k}") for k in "HMS")
            alpha_0 = 15 * (h + m / 60 + s / 3600)
            d, m, s = (header.number(f"PLTDEC{k}") for k in "DMS")
            delta_0 = d + m / 60 + s / 3600
            if header.text("PLTDECSN").strip() == "-":
                delta_0 = -delta_0
        phi_0, theta_0 = 0.0, 0.0
        if self.code in ZENITHAL or self.code == "XPH":  # equation 11
            theta_0 = 90.0
        elif self.code in CONIC:  # equation 110
            theta_0 = self.pv[1]
        # PVi_0 to PVi_4 of the longitude axis, section 2.5 and 2.6
        phi_0, theta_0 = pv_lng.get(1, phi_0), pv_lng.get(2, theta_0)
        self.offset = (0.0, 0.0)
        if pv_lng.get(0):
            self.offset = project(self.code, self.pv, phi_0, theta_0)
        # Section 2.2, with the correction 2.1 of the errata
        phi_p = header.number("LONPOLE", phi_0 + (0 if delta_0 >= theta_0 else 180))
        phi_p = pv_lng.get(3, phi_p)
        latpole = pv_lng.get(4, header.number("LATPOLE", 90.0))
        pole = celestial_pole(alpha_0, delta_0, phi_0, theta_0, phi_p, latpole)
        self.pole = (*pole, phi_p)

    def intermediate(self, pixel) -> np.ndarray:
        """Pixel (the first is 1) to intermediate world coordinates, in the order
        of the axes: Paper I, equation 1, and the draft paper, section 2.1."""
        header, axes = self.header, range(self.naxis)
        pixel = np.asarray(pixel, dtype=float)
        if self.is_dss:
            return np.array(dss(header, pixel))
        p = pixel.copy()
        for j in axes:
            if header.text(f"CPDIS{j + 1}"):
                p[j] += polynomial(header.records[f"DP{j + 1}"], pixel)
        offset = p - self.crpix
        if self.ctype[0].endswith("-SIP"):
            u, v = offset
            offset = np.array([u + sip(header, "A", u, v), v + sip(header, "B", u, v)])
        before = self.matrix @ offset
        after = before.copy()
        for i in axes:
            if header.text(f"CQDIS{i + 1}"):
                after[i] += polynomial(header.records[f"DQ{i + 1}"], before)
        x = after * self.cdelt
        if self.sky:
            lng, lat = self.sky
            x[lng], x[lat] = self.correct(x[lng], x[lat])
        return x

    def world(self, x, native) -> np.ndarray:
        """Intermediate world coordinates to world coordinates. The sky comes from
        the native coordinates that belong to them."""
        world = np.empty(self.naxis)
        for i, (ctype, reference) in enumerate(zip(self.ctype, self.crval)):
            if self.sky and i in self.sky:
                continue
            if ctype[4:] == "-LOG":  # Paper III, equation 5
                world[i] = reference * exp(x[i] / reference)
            elif ctype[4:5] == "-":
                rest = self.header.number("RESTFRQ")
                world[i] = spectral(ctype, rest, reference, x[i])
            else:
                world[i] = reference + x[i]
        if self.sky:
            world[list(self.sky)] = rotate(*native, *self.pole)
        return world

    def solve(self, x: np.ndarray) -> np.ndarray:
        """The pixel with `intermediate(pixel) = x`, by Newton's method."""
        pixel = self.crpix.copy()
        step = np.eye(self.naxis)
        for _ in range(50):
            jacobian = np.column_stack(
                [
                    (self.intermediate(pixel + d) - self.intermediate(pixel - d)) / 2
                    for d in step
                ]
            )
            change = np.linalg.solve(jacobian, x - self.intermediate(pixel))
            pixel += change
            if np.abs(change).max() < 1e-10:
                return pixel
        raise ValueError("no solution for the pixel")

    def points(self, natives, others) -> tuple[list, list, list]:
        """(pixels, intermediate, world) for each native position, with the
        intermediate coordinates of the other axes taken in turn from `others`."""
        pixels, planes, worlds = [], [], []
        for native, other in zip(natives, itertools.cycle(others)):
            x = np.array(other) * np.ones(self.naxis)
            if self.sky:
                xy = np.array(project(self.code, self.pv, *native)) - self.offset
                x[list(self.sky)] = xy
            pixels.append(self.solve(x))
            planes.append(x)
            worlds.append(self.world(x, native))
        return pixels, planes, worlds
