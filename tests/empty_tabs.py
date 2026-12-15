from desktop_runtime import *
from PIL import ImageGrab
base=Path(sys.argv[1]); version=sys.argv[2];exe=base/version/'ruzt-browser'
def key(*args):return subprocess.check_output(['xdotool',*map(str,args)],text=True,timeout=8).strip()
def sample(label):
 time.sleep(2)
 procs=list(linux_processes(p));ram=swap=web=0
 for proc,name in procs:
  web+=name.startswith('WebKitWebProces')
  for ln in (proc/'smaps_rollup').read_text().splitlines():
   if ln.startswith('Pss:'):ram+=int(ln.split()[1])
   if ln.startswith('SwapPss:'):swap+=int(ln.split()[1])
 print('RAM',version,label,len(procs),web,round(ram/1024,1),round(swap/1024,1),flush=True)
 assert p.poll() is None
 return web
with smoke_profile() as folder,web_fixture() as (url,events):
 root=Path(folder);env=profile_env(root,url+'/redirect'); cfg=root/'config/ruzt';cfg.mkdir();(cfg/'adblock-cache.json').write_text(json.dumps(dict(version=2,fetched_at=int(time.time()),hosts=[],cosmetic_global=['.ad-banner'],cosmetic_by_host={})))
 p=subprocess.Popen([exe],cwd=root,env=env)
 try:
  assert_paint(events,'first'); w=key('search','--sync','--onlyvisible','--pid',p.pid,'--name','^Ruzt Browser$').splitlines()[0];key('windowfocus','--sync',w); initial=sample('site')
  for n in range(3):key('key','ctrl+t','sleep','0.8')
  tabs=sample('3-new');key('key','ctrl+1');back=sample('site-again')
  data=json.loads((cfg/'session.json').read_text());assert len(data['tabs'])==4 and data['active_tab']==data['tabs'][0]['id']
  if version!='before':assert (tabs,back)==(initial+1,initial)
  key('key','ctrl+4','sleep','1','key','ctrl+backslash');split=sample('split');assert split>=initial+2
  ImageGrab.grab(xdisplay=os.environ['DISPLAY']).save(base/(version+'-split.png'))
  key('key','ctrl+w','sleep','1','key','ctrl+l','sleep','.3','key','ctrl+a','type',url+'/restored');key('key','Return');assert_paint(events,'restored')
  for _ in range(3): key('key','ctrl+w','sleep','.7')
  assert_saved_address(root,url+'/first');assert sample('closed')==initial
 finally:p.terminate();p.wait(timeout=6)
