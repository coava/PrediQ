"""Local light-DOM reproductions. @ marks the expected element for the harness only."""
from html import escape

ROWS = [
'<table><tr><td data-test-resource-name="Plan">Plan</td><@td class="oc-table-data-cell-tags">tags</td></tr></table>',
'<table><tr><td data-test-resource-name="Plan"><@span data-test-indicator-type="resource-locked">lock</span></td></tr></table>',
'<table><tr class="oc-tbody-tr"><td><span data-test-resource-name="Plan">Plan</span><@img class="oc-resource-thumbnail"></td></tr></table>',
'<table><tr><td data-test-resource-name="Plan"><@span data-test-user-name="Alex">Alex</span></td></tr></table>',
'<div id="sciencemesh-connections"><table><tr><td>Plan</td><@td>Alex</td></tr></table></div>',
'<table><tr data-display="Plan"><td class="actions_column"><div><@a>Edit Volume</a></div></td></tr></table>',
'<table><tbody><tr><td>A</td></tr><tr><td>B</td><td>C</td><td><a>First</a><@a>Second</a></td></tr></tbody></table>',
'<table><tr><@th>Header</th><td><a>(RAW)</a></td></tr></table>',
'<table><@tr><td data="Plan">Plan</td></tr></table>',
'<div id="pipeline-box"><div><div><table><tbody><tr><td>A</td></tr></tbody><@tbody><tr><td>B</td></tr></tbody></table></div></div></div>',
'<ul><li><span class="files-links-name">Plan</span><@button class="link-role-dropdown-toggle">Role</button></li></ul>',
'<ul><li><a>Plan</a><@button><span>Download</span></button></li></ul>',
'<table><tr data-item-id="Plan"><td><@button><span>Download</span></button></td></tr></table>',
'<div id="files-global-search-options"><ul><li class="preview"><@span class="oc-resource-name">Plan</span></li></ul></div>',
'<div class="files-side-bar"><button data-testid="action-handler"><@span>Plan</span></button></div>',
'<div><div><input id="textarea._.targets" name="_.targets"></div><@button type="button">Add</button></div>',
'<table><tr><td><table><tbody><tr><td class="setting-main"><input name="_.ignoreDirPropChanges"></td></tr></tbody></table><div class="advancedLink"><@button>Advanced</button></div></td></tr></table>',
'<div id="main-panel"><div id="view-message"><div id="description"><@div>First</div><div>Other</div></div></div></div>',
'<div id="main-panel"><div class="tab active"><@a>Tab</a></div></div>',
'<@a href="#"><span class="task-link-text">Scan GitLab Project Now</span></a>',
'<div class="account-table"><table><tr><td>Plan</td><td><span><@input aria-label="In-App"></span></td></tr></table></div>',
'<ul><li><h4>Plan</h4><div><@p>Shared</p></div></li></ul>',
'<@form><span>password-protected</span></form>',
'<nav id="files-breadcrumb"><ul><@li><span>Plan</span></li></ul></nav>',
'<label for="Plan">Field</label><@div>Options</div>',
'<table><tr><td>Plan</td><td><@b>Value</b></td></tr></table>',
'<a name="PLAN1">Plan</a><i>Gap</i><@span>First</span><span>Next</span>',
'<p><a name="PLAN1">Plan</a></p><i>Gap</i><@span>First</span><span>Next</span>',
'<a href="#">/Plan</a><@a href="#">(diff)</a>',
'<table><@tr><td><input name="plugin.Plan.enabled"></td></tr></table>',
'<select size="3" name="defaultView"><@option>Plan</option><option>Other</option></select>',
'<div class="inactive"><@a>Plan</a></div><div class="active"><a>Plan</a></div>',
'<@a href="#"><img alt="Console output"></a>',
'<div class="bottom-sticker-inner"><@input type="submit"></div>',
'<button class="hetero-list-add-top">Add Parameter</button><@button>Add Parameter</button>',
'<div class="plugins-for-category"><div class="plugin selected">A</div><@div class="plugin">B</div></div>',
'<@img src="diskUsage/graph/png">',
'<@button>Sign Out</button>',
'<div id="tasks"><div><span><a><@span>Plan</span></a></span></div></div>',
'<div name="columns">Plan<@button title="Delete">Remove</button></div>',
'<table><tr><td data-test-resource-name="Plan"><@button class="files-quick-action-show-shares">Share</button></td></tr></table>',
'<table><tr><td data-test-resource-name="Plan"><@button class="oc-files-actions-move-trigger">Move</button></td></tr></table>',
'<span class="tags-select-tag"><span>Plan</span><@button class="vs__deselect">Remove</button></span>',
'<div class="files-search-filter-title-only"><@button class="item-inline-filter-option" id="choice-true">True</button></div>',
'<@button id="pause-upload-5" aria-label="Pause upload">Pause</button>',
'<div id="edit-public-link-dropdown-1"><button><@span>Rename</span></button></div>',
'<div id="log"><@p>Pending</p><p>Done</p></div>',
'<div class="task"><@span>Branch Indexing</span></div>',
'<table><tr><@th>Executor</th></tr></table>',
'<table><tr><td>A</td></tr></table><table><tr><td><@div>Plan</div></td></tr></table>',
]

VARIANTS = ("base", "wrapped", "reordered", "missing", "ambiguous")
# Hand-labelled policy inputs: qualifying, nonqualifying, boundary distractor.
POLICY = {
    "ratio": [dict(used=80,limit=100),dict(used=79,limit=100),dict(used=1,limit=0)],
    "due": [dict(date="2026-12-15"),dict(date="2026-12-14"),dict(date="2027-01-14")],
    "member": [dict(team="sales"),dict(team="outside"),{}],
    "similar": [dict(label="release plan"),dict(label="archive"),dict(label="release")],
    "permitted": [dict(team="support",approved="yes",locked="no"),dict(team="sales",approved="no",locked="no"),dict(team="sales",approved="yes",locked="yes")],
}

def fixture(number, variant, policy=None):
    import re
    template = ROWS[number-1]
    assert template.count("<@") == 1
    snippets = []
    if policy:
        choices = {"missing":[1,2],"ambiguous":[0,0],"wrapped":[0,2],"reordered":[1,0]}.get(variant,[0,1])
    else:
        choices = {"missing":[], "ambiguous":[0,0]}.get(variant,[0])
    for choice in choices:
        attrs = POLICY[policy][choice] if policy else {}
        extra = ''.join(f' data-{k}="{escape(str(v))}"' for k,v in attrs.items())
        if choice == 0:
            extra += ' data-oracle=""'
        html = re.sub(r'<@(\w+)', lambda m: '<'+m[1]+extra, template)
        snippets.append('<section>'+html+'</section>')
    distractor = '<section><button>Other</button><span>Other</span><a>Other</a><input></section>'
    content = ''.join(snippets)
    if variant == 'wrapped':
        content = '<main><article>'+content+'</article></main>'
    if variant == 'reordered':
        content = content.replace("pause-upload-5","pause-upload-97").replace("dropdown-1","dropdown-88")
        return content + distractor
    return distractor + content
