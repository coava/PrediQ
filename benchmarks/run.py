"""Settled lookup benchmark. Run from the repository root via make benchmark."""
import argparse
import hashlib
import importlib.metadata
import json
import math
import platform
import random
import statistics
import sys
import time
from pathlib import Path
from selenium import webdriver
from playwright.sync_api import sync_playwright

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'sdk/python'))
import selenium_baseline as prediq
import solutions
from fixtures import fixture, VARIANTS, POLICY

CASES = json.loads((HERE/'manifest.json').read_text())
METHODS = ['xpath','playwright','prediq']
INIT = """
document.body.innerHTML=arguments[0];
const items=[...document.querySelectorAll('[data-oracle]')];
for (const el of items) el.removeAttribute("data-oracle");
void document.body.offsetHeight;
return items;
"""
ATTRS = "els=>els.map(e=>Object.fromEntries([...e.attributes].map(a=>[a.name,a.value])))"


def measure(case, variant, synthetic, browser, pw, pq, reps, rng):
    number = case['id']
    policy = case['policy'] if synthetic else None
    body = fixture(number, variant, policy)
    expected = browser.execute_script(INIT,body)
    oracle = pw.evaluate_handle(
        "ids=>ids.map(i=>document.querySelectorAll('*')[i])",
        browser.execute_script("return arguments[0].map(e=>[...document.querySelectorAll('*')].indexOf(e))",expected))
    assert len(expected) == {'missing':0,'ambiguous':2}.get(variant,1)
    locator,query = getattr(solutions,f'case_{number}')(pw)
    if policy:
        rule = getattr(solutions,policy)
        fields = ['data-'+key for key in POLICY[policy][0]]
        query = query.filter(rule, reads=fields)
    plan = pq.explain(query)['steps'][-1]
    samples = {key:[] for key in METHODS}
    failures = {}
    for rep in range(reps+1):
        for method in rng.sample(METHODS,len(METHODS)):
            if method in failures:
                continue
            handles = []
            try:
                start = time.perf_counter_ns()
                if method == 'prediq':
                    hits = pq.find_all(query)
                    plan.update(snapshot_bytes=pq.snapshot_bytes,strategy="projection" if policy else plan["strategy"],callback_candidates=plan["matches"] if policy else 0)
                elif method == 'xpath':
                    hits = browser.find_elements('xpath',case['xpath'])
                    if policy:
                        data = browser.execute_script(f'return ({ATTRS})(arguments[0])',hits)
                        hits = [e for e,d in zip(hits,data,strict=True) if rule(d)]
                else:
                    handles = locator.element_handles()
                    hits = handles
                    if policy:
                        data = pw.evaluate(ATTRS,handles)
                        hits = [e for e,d in zip(handles,data,strict=True) if rule(d)]
                elapsed = (time.perf_counter_ns()-start)/1e6
                correct = hits == expected if method != 'playwright' else oracle.evaluate(
                    "(expected,hits)=>expected.length===hits.length && expected.every((e,i)=>hits[i]===e)",hits)
                if not correct:
                    failures[method] = f"wrong identities: expected {len(expected)}, got {len(hits)}"
                elif rep:
                    samples[method].append(round(elapsed,4))
            except Exception as exc:
                failures[method] = str(exc)[:240]
            finally:
                for h in handles:
                    h.dispose()
    oracle.dispose()
    return [dict(case=number,group=case['group'],split=case['split'],variant=variant,
        method=m,expected=len(expected),policy=policy,error=failures.get(m),
        protocol_messages=None,wire_bytes=None,lookup_calls=1+int(bool(policy) and (m!="prediq" or bool(expected))),
        plan=plan if m=='prediq' else None,ms=samples[m]) for m in METHODS]


def summarize(rows):
    summary={}
    for m in METHODS:
        subset=[r for r in rows if r['method']==m]
        times=sorted(t for r in subset if not r['error'] for t in r['ms'])
        summary[m]=dict(total=len(subset),passed=sum(not r['error'] for r in subset),
            preserved=sum(not r["error"] for r in subset if r["variant"] in ("wrapped","reordered")),
            repairs=sorted({r["case"] for r in subset if r["error"]}),
            median_ms=round(statistics.median(times),4) if times else None,
            p95_ms=times[math.ceil(.95*len(times))-1] if times else None)
    return summary


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--reps',type=int,default=30)
    parser.add_argument('--development',action='store_true')
    parser.add_argument('--out',type=Path,default=HERE.parent/'target/benchmark')
    args=parser.parse_args()
    assert args.reps>=1 and len(CASES)==50
    args.out.mkdir(exist_ok=True,parents=True)
    rng=random.Random(731)
    digest=hashlib.sha256(b''.join((HERE/f).read_bytes() for f in ['manifest.json','solutions.py','fixtures.py'])).hexdigest()
    rows=[]
    options=webdriver.ChromeOptions()
    options.add_argument('--headless')
    options.add_argument('--window-size=1280,900')
    start=time.perf_counter()
    with webdriver.Chrome(options=options) as driver, sync_playwright() as engine:
        driver.get("data:text/html,<style>img,input,option{min-width:15px;min-height:15px}</style><body></body>")
        address=driver.capabilities['goog:chromeOptions']['debuggerAddress']
        chrome=engine.chromium.connect_over_cdp('http://'+address)
        pw=chrome.contexts[0].pages[0]
        pq=prediq.Page(driver)
        meta=dict(chrome=driver.capabilities['browserVersion'],os=platform.platform(),
            python=platform.python_version(),processor=platform.processor(),seed=731,
            versions={k:importlib.metadata.version(k) for k in ('selenium','playwright')},
            setup_seconds=round(time.perf_counter()-start,2),corpus_sha256=digest,reps=args.reps)
        for c in CASES:
            if args.development and c['split']=='held-out': continue
            for synthetic in ([False,True] if c['policy'] else [False]):
                for v in VARIANTS:
                    rows.extend(measure(c,v,synthetic,driver,pw,pq,args.reps,rng))
            if c['id']%5==0: print('Case',c['id'],flush=True)
    base=[r for r in rows if not r['policy']]
    report=dict(meta=meta,base=summarize(base),synthetic=summarize([r for r in rows if r['policy']]),
        splits={s:summarize([r for r in base if r['split']==s]) for s in ('development','held-out')},
        groups={i:summarize([r for r in base if r['group']==i]) for i in range(1,6)},
        failures=[r for r in rows if r['error']])
    (args.out/'raw.jsonl').write_text(''.join(json.dumps(r)+'\n' for r in rows))
    (args.out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')
    print(report['base'],report['synthetic'])
    print('Failures',[(r['case'],r['variant'],r['method']) for r in report['failures']][:20])
    if any(r['error'] for r in rows if r['method']=='prediq'): sys.exit(1)


if __name__=='__main__':
    main()
