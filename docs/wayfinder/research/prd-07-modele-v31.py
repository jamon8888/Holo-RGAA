"""Scénario de référence v3.1 (ticket prd-07). Réutilise le modèle v3 ; corrige : attrition, démarrage T3 2027,
clients 2027 réduits, consultants 100 en 2029, CIR (assiette personnel R&D x1,4, encaissé N+1).
Usage : python3 -I prd-07-modele-v31.py"""
import importlib.util, copy, os
here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("v3", os.path.join(here, "modele_projection_v3.py"))
v3 = importlib.util.module_from_spec(spec); spec.loader.exec_module(v3)

BASE = copy.deepcopy(v3.HYP)  # v3.HYP est écrasé à chaque run : toujours repartir de cette copie
CHURN = {"Agences": .10, "Consultants": .30, "Cabinets": .15, "E-commerçants": .10, "Sur site": 0.0}
ENDS = {"Agences": [10, 55, 120], "Consultants": [25, 60, 100], "Cabinets": [2, 12, 25],
        "E-commerçants": [0, 6, 15], "Sur site": [1, 4, 9]}
RD_TIME = 0.8   # hypothèse : part du temps des développeurs et de la direction technique affectée à la R&D éligible
FORFAIT = 1.4   # forfait de fonctionnement 40 % du personnel

def key(name):
    for k in CHURN:
        if name.startswith(k) or k in name: return k
    return "Agences" if name.startswith("Agences") else name

# Effectif du prudent : recrutements conditionnés à l'ARR (règle B.11), ETP moyens 2027/2028/2029
PRUDENT_FTE = {"Développeurs": [2, 2, 3], "Expert": [0.75, 1, 1], "Ventes": [0.5, 1, 2],
               "Succès": [0.25, 0.5, 1], "Marketing": [0, 0.5, 1]}

def run(scale=1.0, only_agencies=False, fte=None):
    h = copy.deepcopy(BASE)
    for role, (cost, f) in list(h["roles"].items()):
        for pre, new in (fte or {}).items():
            if role.startswith(pre): h["roles"][role] = (cost, new)
    h["launch_months"] = 6
    for name, s in h["segments"].items():
        k = key(name); s["end"] = ENDS[k][:]
        if only_agencies and k != "Agences": s["end"] = [0, 0, 0]
    v3.HYP.clear(); v3.HYP.update(h)
    r = v3.project(scale)
    # commissions sur ajouts bruts (net + remplacement de l'attrition)
    extra = [0.0] * 3
    for name, s in h["segments"].items():
        ends = [round(e * scale) for e in s["end"]]; c = CHURN[key(name)]
        for i in range(3):
            start = ends[i-1] if i else 0
            extra[i] += c * (start + ends[i]) / 2 * s["mrr"] * 12 * h["variable_sales_rate"] if i else 0
    ebitda = [r["ebitda"][i] - extra[i] for i in range(3)]
    rd = [0.0] * 3
    for role, (cost, ftes) in h["roles"].items():
        if role.startswith(("Développeurs", "Direction technique")):
            for i in range(3): rd[i] += cost * ftes[i]
    cir = [rd[i] * RD_TIME * FORFAIT * 0.30 for i in range(3)]
    cash = [ebitda[i] + (cir[i-1] if i else 0) for i in range(3)]
    cum, a = [], 0.0
    for x in cash: a += x; cum.append(a)
    return dict(ca=r["revenue"], arr=r["arr_end"], ebitda=ebitda, cir=cir, cum=cum, cust=r["customers"])

def k(a): return [round(x / 1000) for x in a]
for label, kw in [("Prudent (x0,6) effectif v3", dict(scale=.6)),
                  ("Prudent (x0,6) effectif conditionnel", dict(scale=.6, fte=PRUDENT_FTE)), ("Central", dict()), ("Ambitieux (x1,6)", dict(scale=1.6)),
                  ("Agences seules (stress)", dict(only_agencies=True))]:
    o = run(**kw)
    print(f"{label:26s} clients{o['cust']} CA{k(o['ca'])} ARR{k(o['arr'])} EBITDA{k(o['ebitda'])} "
          f"CIR{k(o['cir'])} tréso cum{k(o['cum'])} point bas {min(k(o['cum']))} k€")
