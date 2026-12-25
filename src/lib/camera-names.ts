/** Friendly names for the codes cameras and phones write into their files.
 *  Pure, no imports: `scripts/check-library.mjs` runs it in CI.
 *
 *  Only codes with one meaning are listed. A code that isn't here is shown as
 *  the file has it, with its maker in front. */

/** Samsung: the start of the code decides, the rest is the region. */
const SAMSUNG: Record<string, string> = {
  "SM-G900": "Galaxy S5", "SM-G920": "Galaxy S6", "SM-G925": "Galaxy S6 edge", "SM-G928": "Galaxy S6 edge+",
  "SM-G930": "Galaxy S7", "SM-G935": "Galaxy S7 edge", "SM-G950": "Galaxy S8", "SM-G955": "Galaxy S8+",
  "SM-G960": "Galaxy S9", "SM-G965": "Galaxy S9+", "SM-G970": "Galaxy S10e", "SM-G973": "Galaxy S10",
  "SM-G975": "Galaxy S10+", "SM-G977": "Galaxy S10 5G", "SM-G980": "Galaxy S20", "SM-G981": "Galaxy S20",
  "SM-G985": "Galaxy S20+", "SM-G986": "Galaxy S20+", "SM-G988": "Galaxy S20 Ultra", "SM-G780": "Galaxy S20 FE",
  "SM-G781": "Galaxy S20 FE", "SM-G990": "Galaxy S21 FE", "SM-G991": "Galaxy S21", "SM-G996": "Galaxy S21+",
  "SM-G998": "Galaxy S21 Ultra", "SM-S901": "Galaxy S22", "SM-S906": "Galaxy S22+", "SM-S908": "Galaxy S22 Ultra",
  "SM-S911": "Galaxy S23", "SM-S916": "Galaxy S23+", "SM-S918": "Galaxy S23 Ultra", "SM-S711": "Galaxy S23 FE",
  "SM-S921": "Galaxy S24", "SM-S926": "Galaxy S24+", "SM-S928": "Galaxy S24 Ultra", "SM-S721": "Galaxy S24 FE",
  "SM-S931": "Galaxy S25", "SM-S936": "Galaxy S25+", "SM-S938": "Galaxy S25 Ultra", "SM-S937": "Galaxy S25 Edge",
  "SM-N910": "Galaxy Note 4", "SM-N920": "Galaxy Note 5", "SM-N950": "Galaxy Note 8", "SM-N960": "Galaxy Note 9",
  "SM-N970": "Galaxy Note 10", "SM-N971": "Galaxy Note 10", "SM-N975": "Galaxy Note 10+", "SM-N976": "Galaxy Note 10+",
  "SM-N980": "Galaxy Note 20", "SM-N981": "Galaxy Note 20", "SM-N985": "Galaxy Note 20 Ultra",
  "SM-N986": "Galaxy Note 20 Ultra", "SM-F711": "Galaxy Z Flip3", "SM-F721": "Galaxy Z Flip4",
  "SM-F731": "Galaxy Z Flip5", "SM-F741": "Galaxy Z Flip6", "SM-F916": "Galaxy Z Fold2", "SM-F926": "Galaxy Z Fold3",
  "SM-F936": "Galaxy Z Fold4", "SM-F946": "Galaxy Z Fold5", "SM-F956": "Galaxy Z Fold6", "SM-A505": "Galaxy A50",
  "SM-A515": "Galaxy A51", "SM-A525": "Galaxy A52", "SM-A526": "Galaxy A52 5G", "SM-A528": "Galaxy A52s",
  "SM-A536": "Galaxy A53", "SM-A546": "Galaxy A54", "SM-A556": "Galaxy A55", "SM-A705": "Galaxy A70",
  "SM-A715": "Galaxy A71", "SM-A736": "Galaxy A73",
};

/** Everyone else: the whole code, in capitals. */
const CODES: Record<string, string> = {
  // DJI writes the camera module, not the product.
  FC7203: "DJI Mavic Mini", FC7303: "DJI Mini 2", FC3682: "DJI Mini 3", FC3582: "DJI Mini 3 Pro",
  FC8482: "DJI Mini 4 Pro", FC220: "DJI Mavic Pro", FC2103: "DJI Mavic Air", FC3170: "DJI Mavic Air 2",
  FC3411: "DJI Air 2S", FC2204: "DJI Mavic 2 Zoom", "L1D-20C": "DJI Mavic 2 Pro", "L2D-20C": "DJI Mavic 3",
  FC330: "DJI Phantom 4", FC6310: "DJI Phantom 4 Pro", "PP-101": "DJI Osmo Pocket 3", AC203: "DJI Osmo Action 4",
  AC204: "DJI Osmo Action 5 Pro", OT110: "DJI Osmo Pocket",
  "ONEPLUS A3000": "OnePlus 3", "ONEPLUS A3003": "OnePlus 3", "ONEPLUS A3010": "OnePlus 3T",
  "ONEPLUS A5000": "OnePlus 5", "ONEPLUS A5010": "OnePlus 5T", "ONEPLUS A6000": "OnePlus 6",
  "ONEPLUS A6003": "OnePlus 6", "ONEPLUS A6010": "OnePlus 6T", "ONEPLUS A6013": "OnePlus 6T",
  GM1900: "OnePlus 7", GM1901: "OnePlus 7", GM1903: "OnePlus 7", GM1905: "OnePlus 7", GM1910: "OnePlus 7 Pro",
  GM1911: "OnePlus 7 Pro", GM1913: "OnePlus 7 Pro", GM1917: "OnePlus 7 Pro", HD1900: "OnePlus 7T",
  HD1901: "OnePlus 7T", HD1903: "OnePlus 7T", HD1905: "OnePlus 7T", IN2010: "OnePlus 8", IN2011: "OnePlus 8",
  IN2013: "OnePlus 8", IN2015: "OnePlus 8", IN2020: "OnePlus 8 Pro", IN2021: "OnePlus 8 Pro",
  IN2023: "OnePlus 8 Pro", IN2025: "OnePlus 8 Pro", LE2110: "OnePlus 9", LE2111: "OnePlus 9", LE2113: "OnePlus 9",
  LE2115: "OnePlus 9", LE2120: "OnePlus 9 Pro", LE2121: "OnePlus 9 Pro", LE2123: "OnePlus 9 Pro",
  LE2125: "OnePlus 9 Pro", U1I: "Sony Ericsson Satio",
};

/** Makers as people write them. The key is how the tag starts, in capitals. */
const MAKERS: [string, string][] = [
  ["NIKON", "Nikon"], ["EASTMAN KODAK", "Kodak"], ["KODAK", "Kodak"], ["SAMSUNG", "Samsung"], ["CANON", "Canon"],
  ["FUJIFILM", "Fujifilm"], ["OLYMPUS", "Olympus"], ["OM DIGITAL", "OM System"], ["PANASONIC", "Panasonic"],
  ["SONY ERICSSON", "Sony Ericsson"], ["SONY", "Sony"], ["LEICA", "Leica"], ["PENTAX", "Pentax"], ["RICOH", "Ricoh"],
  ["CASIO", "Casio"], ["HEWLETT-PACKARD", "HP"], ["MOTOROLA", "Motorola"], ["HUAWEI", "Huawei"], ["HTC", "HTC"],
  ["LG ELECTRONICS", "LG"], ["LGE", "LG"], ["XIAOMI", "Xiaomi"], ["ONEPLUS", "OnePlus"], ["OPPO", "Oppo"],
  ["VIVO", "Vivo"], ["REALME", "Realme"], ["GOOGLE", "Google"], ["APPLE", "Apple"], ["DJI", "DJI"], ["GOPRO", "GoPro"],
  ["MICROSOFT", "Microsoft"], ["NOKIA", "Nokia"], ["ASUS", "Asus"], ["LENOVO", "Lenovo"], ["NOTHING", "Nothing"],
  ["INSTA360", "Insta360"], ["ARASHI VISION", "Insta360"],
];

/** Phones known by their own name, without the maker. */
const OWN_NAME = /^(iphone|ipad|ipod|galaxy|pixel|redmi|poco|lumia)\b/i;

/** The name to show for a file's make and model tags; "" when it has neither. */
export function cameraName(make: string, model: string): string {
  const mk = make.trim().replace(/\s+/g, " ");
  const md = model.trim().replace(/\s+/g, " ");
  const maker = MAKERS.find(([k]) => mk.toUpperCase().startsWith(k))?.[1] ?? mk;
  if (!md) return maker;
  const code = md.toUpperCase();

  const sm = /^(?:SAMSUNG[ -])?(SM-[A-Z]\d{3})/.exec(code);
  if (sm && SAMSUNG[sm[1]]) return SAMSUNG[sm[1]];
  if (CODES[code]) return CODES[code];
  // The same camera names itself three ways across firmware and file types.
  const pocket = /^(?:DJI )?OSMO ?POCKET ?(\d)$/.exec(code) ?? /^(?:DJI )POCKET ?(\d)$/.exec(code);
  if (pocket) return pocket[1] === "2" ? "DJI Pocket 2" : `DJI Osmo Pocket ${pocket[1]}`;
  if (OWN_NAME.test(md)) return md;

  // "NIKON D5200", "KODAK C663 ZOOM DIGITAL CAMERA": the maker once, in
  // ordinary letters, and without the words that say it is a camera.
  let rest = md;
  if (maker && code.startsWith(maker.toUpperCase() + " ")) rest = md.slice(maker.length + 1);
  rest = rest.replace(/ (ZOOM )?DIGITAL (STILL )?CAMERA$/i, (_, z) => (z ? " Zoom" : ""));
  rest = rest.replace(/^COOLPIX\b/, "Coolpix").replace(/^HERO(?=\d)/, "Hero");
  return maker && !rest.toUpperCase().startsWith(maker.toUpperCase()) ? `${maker} ${rest}` : rest;
}

/** What a file with no camera in it is listed under. */
export const NO_CAMERA = "Not recorded";
