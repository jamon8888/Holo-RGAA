"""Modèle de projection business — RGAA Consultant Suite (2027-2029).

Toutes les hypothèses sont dans HYP. Modifier une valeur puis relancer :
    python3 modele_projection.py            # affiche les tableaux et écrit projection.xlsx si openpyxl est présent
Les montants sont en euros HT. Les clients sont des effectifs de fin d'année ; le revenu
récurrent d'une année utilise la moyenne (début + fin) / 2, sauf l'année de lancement
où il est pondéré par les mois réellement commercialisés.
"""
from __future__ import annotations

import sys

YEARS = [2027, 2028, 2029]

HYP = {
    # --- Segments : prix mensuel moyen, coût direct mensuel moyen, clients fin d'année (scénario central)
    "segments": {
        # Agences et ESN e-commerce (angle de tête) : mix 40 % Agence 10, 45 % Agence 25, 15 % Agence 50
        "Agences web / ESN (Conformité continue)": dict(
            mrr=0.40 * 490 + 0.45 * 990 + 0.15 * 1690,
            # coût direct : sites moyens (0,4*10+0,45*25+0,15*50=22,75) x 62 €/an (CI optimisée, central) / 12
            cogs=(0.40 * 10 + 0.45 * 25 + 0.15 * 50) * 62 / 12,
            end=[15, 55, 120],
        ),
        # Consultants indépendants : 29 €/mois + 3 audits complets à 49 €
        "Consultants indépendants": dict(mrr=29 + 3 * 49, cogs=3 * 4.19 + 1.0, end=[40, 110, 200]),
        # Cabinets d'audit : 5 sièges à 59 € + 5 audits supplémentaires à 39 €
        "Cabinets d'audit RGAA": dict(mrr=5 * 59 + 5 * 39, cogs=20 * 4.19 + 5.0, end=[3, 12, 25]),
        # E-commerçants en direct (multi-sites, multi-pays) : 1 490 €/mois, ~40 sites
        "E-commerçants en direct": dict(mrr=1490, cogs=40 * 62 / 12 + 30, end=[0, 6, 15]),
        # Sur site / secteur public / ESN (licence annuelle moyenne 30 000 €, formule Standard)
        "Sur site (public, ESN)": dict(mrr=30000 / 12, cogs=(1780 + 10 * 500) / 12, end=[1, 4, 9]),
    },
    # mois commercialisés l'année de lancement (pilote M1 au T2 2027)
    "launch_months": 8,
    # --- Services (non récurrents)
    "services": {
        # mises en service sur site : 11 000 € par nouveau client sur site, coût 5 000 €
        "setup_price": 11000, "setup_cost": 5000,
        # formation / certification : par nouveau client agence ou cabinet
        "training_price": 1100, "training_cost": 500,
    },
    "payment_fee_rate": 0.015,
    # --- Infrastructure de base (hébergement, passerelle, monitoring), €/an
    "infra_base": [9000, 18000, 36000],
    # --- Effectifs (ETP moyens sur l'année) et coût chargé annuel par rôle
    "roles": {
        "Direction / commerce (fondateur)": (95000, [1, 1, 1]),
        "Direction technique (fondateur)": (110000, [1, 1, 1]),
        "Développeurs Rust / plateforme": (80000, [2, 3, 5]),
        "Expert RGAA / calibration / qualité": (70000, [0.75, 1, 2]),
        "Ventes / partenariats": (75000, [0.5, 2, 3]),
        "Succès client / support": (55000, [0.25, 1, 2]),
        "Marketing / contenu": (65000, [0, 1, 1]),
    },
    "variable_sales_rate": 0.08,          # commissions sur nouveau revenu récurrent annuel signé
    "marketing_programs": [40000, 90000, 160000],
    "ga": [60000, 90000, 130000],         # juridique, comptabilité, assurances, outils, déplacements
    "labelling": [30000, 30000, 40000],   # double étiquetage humain pour la calibration
    "partner_commission_rate": 0.15,      # commission prescripteurs (cabinets) sur le revenu agences apporté
    "partner_share_of_agency": 0.30,      # part du revenu agences apportée par des prescripteurs
    # aides : CIR sur dépenses de R&D éligibles (à valider) — taux et assiette
    "cir_rate": 0.30, "rd_share_of_dev": 0.70,
}

SCENARIOS = {"Prudent": 0.6, "Central": 1.0, "Ambitieux": 1.6}


def project(scale: float = 1.0) -> dict:
    h = HYP
    seg_rows = {}
    rev_rec = [0.0] * 3
    cogs = [0.0] * 3
    customers_total = [0] * 3
    new_arr = [0.0] * 3
    for name, s in h["segments"].items():
        ends = [round(e * scale) for e in s["end"]]
        rev = []
        for i in range(3):
            start = 0 if i == 0 else ends[i - 1]
            if i == 0:
                avg_months = ends[0] / 2 * h["launch_months"]
            else:
                avg_months = (start + ends[i]) / 2 * 12
            r = avg_months * s["mrr"]
            rev.append(r)
            rev_rec[i] += r
            cogs[i] += avg_months * s["cogs"]
            customers_total[i] += ends[i]
            new_arr[i] += max(0, ends[i] - start) * s["mrr"] * 12
        seg_rows[name] = dict(end=ends, rev=rev, arr_end=[e * s["mrr"] * 12 for e in ends])
    # services
    onsite = seg_rows["Sur site (public, ESN)"]["end"]
    ag = seg_rows["Agences web / ESN (Conformité continue)"]["end"]
    cab = seg_rows["Cabinets d'audit RGAA"]["end"]
    svc_rev, svc_cost = [], []
    for i in range(3):
        new_onsite = onsite[i] - (onsite[i - 1] if i else 0)
        new_train = (ag[i] - (ag[i - 1] if i else 0)) + (cab[i] - (cab[i - 1] if i else 0))
        svc_rev.append(new_onsite * h["services"]["setup_price"] + new_train * h["services"]["training_price"])
        svc_cost.append(new_onsite * h["services"]["setup_cost"] + new_train * h["services"]["training_cost"])
    revenue = [rev_rec[i] + svc_rev[i] for i in range(3)]
    fees = [revenue[i] * h["payment_fee_rate"] for i in range(3)]
    agency_rev = seg_rows["Agences web / ESN (Conformité continue)"]["rev"]
    partner = [agency_rev[i] * h["partner_share_of_agency"] * h["partner_commission_rate"] for i in range(3)]
    cogs_total = [cogs[i] + svc_cost[i] + h["infra_base"][i] + fees[i] + partner[i] for i in range(3)]
    gross = [revenue[i] - cogs_total[i] for i in range(3)]
    # opex
    staff = [0.0] * 3
    fte = [0.0] * 3
    dev_cost = [0.0] * 3
    for role, (cost, ftes) in h["roles"].items():
        for i in range(3):
            staff[i] += cost * ftes[i]
            fte[i] += ftes[i]
            if role.startswith("Développeurs") or role.startswith("Direction technique") or role.startswith("Expert"):
                dev_cost[i] += cost * ftes[i]
    commissions = [new_arr[i] * h["variable_sales_rate"] for i in range(3)]
    opex = [staff[i] + commissions[i] + h["marketing_programs"][i] + h["ga"][i] + h["labelling"][i] for i in range(3)]
    ebitda = [gross[i] - opex[i] for i in range(3)]
    cir = [dev_cost[i] * h["rd_share_of_dev"] * h["cir_rate"] for i in range(3)]
    cash_flow = [ebitda[i] + cir[i] for i in range(3)]  # CIR encaissé l'année suivante en réalité : simplification
    cum = []
    acc = 0.0
    for c in cash_flow:
        acc += c
        cum.append(acc)
    arr_end = [sum(r["arr_end"][i] for r in seg_rows.values()) for i in range(3)]
    return dict(seg=seg_rows, rev_rec=rev_rec, svc=svc_rev, revenue=revenue, cogs=cogs_total, gross=gross,
                staff=staff, fte=fte, opex=opex, ebitda=ebitda, cir=cir, cash=cash_flow, cum=cum,
                arr_end=arr_end, customers=customers_total)


def k(x: float) -> str:
    return f"{x/1000:,.0f} k€".replace(",", " ")


def print_tables() -> None:
    c = project(1.0)
    print("== Scénario central ==")
    print("| Segment | Clients fin 2027 | fin 2028 | fin 2029 | CA récurrent 2027 | 2028 | 2029 | ARR fin 2029 |")
    print("|---|---|---|---|---|---|---|---|")
    for n, r in c["seg"].items():
        print(f"| {n} | {r['end'][0]} | {r['end'][1]} | {r['end'][2]} | {k(r['rev'][0])} | {k(r['rev'][1])} | {k(r['rev'][2])} | {k(r['arr_end'][2])} |")
    print()
    rows = [("CA récurrent", "rev_rec"), ("CA services", "svc"), ("**Chiffre d'affaires**", "revenue"),
            ("Coûts directs (IA, infra, support direct, frais, commissions partenaires)", "cogs"),
            ("**Marge brute**", "gross"), ("Masse salariale", "staff"), ("Charges d'exploitation totales", "opex"),
            ("**EBITDA**", "ebitda"), ("CIR estimé (à valider)", "cir"), ("Flux de trésorerie (EBITDA + CIR)", "cash"),
            ("**Trésorerie cumulée**", "cum"), ("ARR fin d'année", "arr_end")]
    print("| Poste | 2027 | 2028 | 2029 |")
    print("|---|---|---|---|")
    for label, key in rows:
        v = c[key]
        print(f"| {label} | {k(v[0])} | {k(v[1])} | {k(v[2])} |")
    gm = [c["gross"][i] / c["revenue"][i] * 100 if c["revenue"][i] else 0 for i in range(3)]
    print(f"| Taux de marge brute | {gm[0]:.0f} % | {gm[1]:.0f} % | {gm[2]:.0f} % |")
    print(f"| Effectif (ETP moyens) | {c['fte'][0]:.1f} | {c['fte'][1]:.1f} | {c['fte'][2]:.1f} |")
    print(f"| Clients payants fin d'année | {c['customers'][0]} | {c['customers'][1]} | {c['customers'][2]} |")
    print()
    print("== Scénarios ==")
    print("| Scénario | CA 2027 | CA 2028 | CA 2029 | ARR fin 2029 | EBITDA 2029 | Besoin de financement (point bas) |")
    print("|---|---|---|---|---|---|---|")
    for name, s in SCENARIOS.items():
        p = project(s)
        low = min(0.0, min(p["cum"]))
        print(f"| {name} | {k(p['revenue'][0])} | {k(p['revenue'][1])} | {k(p['revenue'][2])} | {k(p['arr_end'][2])} | {k(p['ebitda'][2])} | {k(-low)} |")


def write_xlsx(path: str) -> None:
    from openpyxl import Workbook
    from openpyxl.styles import Font

    wb = Workbook()
    ws = wb.active
    ws.title = "Synthèse"
    for name, s in SCENARIOS.items():
        p = project(s)
        ws.append([f"Scénario {name}"])
        ws.cell(ws.max_row, 1).font = Font(bold=True)
        ws.append(["Poste", *YEARS])
        for label, key in [("CA récurrent", "rev_rec"), ("CA services", "svc"), ("Chiffre d'affaires", "revenue"),
                           ("Coûts directs", "cogs"), ("Marge brute", "gross"), ("Masse salariale", "staff"),
                           ("Charges d'exploitation", "opex"), ("EBITDA", "ebitda"), ("CIR estimé", "cir"),
                           ("Flux de trésorerie", "cash"), ("Trésorerie cumulée", "cum"), ("ARR fin d'année", "arr_end")]:
            ws.append([label, *[round(v) for v in p[key]]])
        ws.append(["Clients payants fin d'année", *p["customers"]])
        ws.append([])
    ws2 = wb.create_sheet("Segments (central)")
    c = project(1.0)
    ws2.append(["Segment", "Prix mensuel moyen", "Coût direct mensuel", "Clients 2027", "2028", "2029",
                "CA 2027", "CA 2028", "CA 2029"])
    for n, s in HYP["segments"].items():
        r = c["seg"][n]
        ws2.append([n, round(s["mrr"]), round(s["cogs"], 1), *r["end"], *[round(v) for v in r["rev"]]])
    ws3 = wb.create_sheet("Hypothèses")
    ws3.append(["Hypothèse", "Valeur"])
    for key, val in HYP.items():
        if key != "segments":
            ws3.append([key, str(val)])
    wb.save(path)


if __name__ == "__main__":
    print_tables()
    if len(sys.argv) > 1:
        write_xlsx(sys.argv[1])
        print(f"\nÉcrit : {sys.argv[1]}")
