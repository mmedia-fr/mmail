#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Politique de confidentialité pour la page « Information » de l'installeur.

    python build/confidentialite-rtf.py CONFIDENTIALITE.md dist/CONFIDENTIALITE.rtf

CONFIDENTIALITE.md reste en markdown dans le dépôt, où GitHub le met en forme.
L'installeur Windows (InfoBeforeFile, cf. build/socle-mmail.iss) l'afficherait
tel quel : dièses des titres, tirets, astérisques, liens entre crochets. Ce
script en tire un RTF, que la page sait afficher : titres en gras, listes à
puces en retrait, liens écrits « texte (adresse) », caractères accentués en
\\uN (le RTF est en ASCII). Il ne connaît que ce que le document emploie :
titres « # » et « ## », paragraphes, listes « - » sur deux niveaux, gras,
code et liens dans le texte. Un reste de balisage le fait échouer, et la
construction avec lui.
"""

import re
import sys

# Corps en Segoe UI 9 points, comme l'assistant d'Inno Setup ; tailles en
# demi-points.
TAILLE_CORPS = 18
TAILLE_TITRE = {0: 26, 1: 22, 2: 19}  # titre du document, « # », « ## »
RETRAIT_PUCE = 300  # twips, par niveau de liste
ESPACE_APRES = 100  # twips après un paragraphe ou un titre

INLINE = re.compile(r"\*\*(?P<gras>.+?)\*\*|`(?P<code>[^`]+)`|\[(?P<texte>[^\]]+)\]\((?P<adresse>[^)\s]+)\)")


def echapper(texte):
    """Texte brut -> RTF : caractères de contrôle échappés, non-ASCII en \\uN."""
    sortie = []
    for c in texte:
        if c in "\\{}":
            sortie.append("\\" + c)
        elif c == " ":
            sortie.append("\\~")
        elif ord(c) < 128:
            sortie.append(c)
        else:
            # Unités UTF-16 (deux au-delà du plan de base), en entiers signés.
            octets = c.encode("utf-16-le")
            for i in range(0, len(octets), 2):
                code = int.from_bytes(octets[i : i + 2], "little")
                sortie.append("\\u%d?" % (code - 65536 if code > 32767 else code))
    return "".join(sortie)


def en_ligne(texte):
    """Une ligne de markdown -> RTF : gras, code (en clair), liens « texte (adresse) »."""
    # Espaces insécables de la typographie française : la page ne coupe pas la
    # ligne entre un guillemet et son mot, ni avant « : », « ; », « ! », « ? ».
    texte = re.sub(r"« ", "«\u00a0", texte)
    texte = re.sub(r" (»|:|;|!|\?)", "\u00a0\\1", texte)
    sortie = []
    debut = 0
    for m in INLINE.finditer(texte):
        sortie.append(echapper(texte[debut : m.start()]))
        if m.group("gras") is not None:
            sortie.append("{\\b " + echapper(m.group("gras")) + "}")
        elif m.group("code") is not None:
            sortie.append(echapper(m.group("code")))
        else:
            texte_lien, adresse = m.group("texte"), m.group("adresse")
            sortie.append(echapper(texte_lien if texte_lien == adresse else "%s (%s)" % (texte_lien, adresse)))
        debut = m.end()
    sortie.append(echapper(texte[debut:]))
    resultat = "".join(sortie)
    restes = [r for r in ("**", "`", "](") if r in resultat]
    if restes:
        raise SystemExit("confidentialite-rtf : balisage non reconnu %s dans : %s" % (restes, texte))
    return resultat


def convertir(markdown):
    blocs = []
    premier_titre = True
    paragraphe = []

    def clore_paragraphe():
        if paragraphe:
            texte = " ".join(l.strip() for l in paragraphe)
            blocs.append("\\pard\\sa%d\\fs%d %s\\par" % (ESPACE_APRES, TAILLE_CORPS, en_ligne(texte)))
            paragraphe.clear()

    for ligne in markdown.splitlines():
        ligne = ligne.rstrip()
        titre = re.match(r"^(#{1,2}) (.+)$", ligne)
        puce = re.match(r"^( *)[-*] (.+)$", ligne)
        if not ligne.strip():
            clore_paragraphe()
        elif titre:
            clore_paragraphe()
            niveau = 0 if premier_titre else len(titre.group(1))
            premier_titre = False
            avant = 0 if not blocs else ESPACE_APRES * 2
            blocs.append(
                "\\pard\\keepn\\sb%d\\sa%d\\b\\fs%d %s\\b0\\fs%d\\par"
                % (avant, ESPACE_APRES, TAILLE_TITRE[niveau], en_ligne(titre.group(2)), TAILLE_CORPS)
            )
        elif puce:
            clore_paragraphe()
            niveau = 1 + len(puce.group(1)) // 2
            retrait = RETRAIT_PUCE * niveau
            signe = "\\bullet" if niveau == 1 else "\\endash"
            blocs.append(
                "\\pard\\fi-%d\\li%d\\tx%d\\sa%d\\fs%d %s\\tab %s\\par"
                % (RETRAIT_PUCE, retrait, retrait, ESPACE_APRES // 2, TAILLE_CORPS, signe, en_ligne(puce.group(2)))
            )
        elif ligne.lstrip().startswith("#"):
            raise SystemExit("confidentialite-rtf : titre de niveau non pris en charge : %s" % ligne)
        else:
            paragraphe.append(ligne)
    clore_paragraphe()
    entete = "{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1{\\fonttbl{\\f0\\fswiss\\fcharset0 Segoe UI;}}\\f0"
    return entete + "\r\n" + "\r\n".join(blocs) + "\r\n}\r\n"


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    with open(sys.argv[1], encoding="utf-8") as f:
        rtf = convertir(f.read())
    with open(sys.argv[2], "w", encoding="ascii", newline="") as f:
        f.write(rtf)


if __name__ == "__main__":
    main()
