"""Synthesises the demo beat (140 BPM, F minor, drop at bar 5). usage: beat.py out.wav [bars]"""
import numpy as np, sys, wave
SR=44100; BPM=140; B=60/BPM; bars=int(sys.argv[2]) if len(sys.argv)>2 else 20
N=int((bars*4*B+1.5)*SR); L=np.zeros(N); R=np.zeros(N); rng=np.random.default_rng(3)
def put(x,t,g=1,pan=0):
    i=int(t*SR); n=min(len(x),N-i)
    if n>0: L[i:i+n]+=x[:n]*g*np.sqrt((1-pan)/2)*1.414; R[i:i+n]+=x[:n]*g*np.sqrt((1+pan)/2)*1.414
T=lambda d:np.arange(int(d*SR))/SR
hz=lambda m:440*2**((m-69)/12)
def lp(x,fc):
    from scipy.signal import butter,sosfilt
    return sosfilt(butter(2,min(fc,SR*.45),fs=SR,output='sos'),x)
def bp(x,a,b):
    from scipy.signal import butter,sosfilt
    return sosfilt(butter(2,[a,b],'band',fs=SR,output='sos'),x)
def kick():
    t=T(.32); f=46+190*np.exp(-t*42); return np.tanh(np.sin(2*np.pi*np.cumsum(f)/SR)*2.2)*np.exp(-t*10)+bp(rng.normal(size=len(t)),2000,7000)*np.exp(-t*240)*.5
def sub(m,d,to=None):
    t=T(d); f=np.full(len(t),hz(m)); 
    if to: f=hz(m)*(hz(to)/hz(m))**np.clip((t-d*.45)/.12,0,1)
    f=f*(1+.9*np.exp(-t*60)); x=np.tanh(np.sin(2*np.pi*np.cumsum(f)/SR)*2.6)*.8; return x*np.minimum(1,(d-t)/.03)*np.exp(-t*1.1)
def clap():
    t=T(.28); n=rng.normal(size=len(t)); e=sum(np.where(t>o,np.exp(-(t-o)*90),0) for o in(0,.011,.022))+np.exp(-t*17)*.5; return bp(n,900,6500)*e*.9
def hat(d=.05): t=T(d*4); return bp(rng.normal(size=len(t)),7500,16000)*np.exp(-t/d*1.4)
def bell(m,d=1.6):
    t=T(d); f=hz(m); x=np.sin(2*np.pi*f*t+1.6*np.exp(-t*6)*np.sin(2*np.pi*f*3.01*t))+.35*np.sin(2*np.pi*f*2*t)*np.exp(-t*5); return x*np.exp(-t*2.6)*.34
def pad(ms,d,fc=1500):
    t=T(d); x=np.zeros(len(t))
    for m in ms:
        for k in(-.07,0,.08): p=(hz(m+k)*t+rng.random())%1; x+=2*p-1
    return lp(x/len(ms)/3,fc)*np.minimum(1,t/.25)*np.minimum(1,(d-t)/.4)
bar=4*B; ch=[[53,60,65,68,72],[49,56,65,68,72],[56,60,63,68,75],[51,58,63,67,70]]; root=[29,25,32,27]
mel=[(0,84),(.75,80),(1.5,79),(2.25,80),(3,77),(3.5,75),(4.5,77),(6,72),(6.75,75),(7.5,77)]
for b in range(bars):
    c=b%4; t0=b*bar; quiet=b<4 or (12<=b<14)
    put(pad(ch[c],bar+.3,700 if b<2 else 1300 if quiet else 1900),t0,.34)
    if b%2==0:
        for o,m in mel:
            put(bell(m),t0+o*B,.5,.3*np.sin(o*2)); put(bell(m),t0+(o+.75)*B,.16,-.5*np.sin(o*2))
    last=(b==3 or b==13)
    if quiet:
        if b in(2,3,13):
            for s in range(16): 
                if not(last and s>=14): put(hat(.03),t0+s*B/4,.10+.02*(s%4==0),.2)
        if last:
            for i,s in enumerate(np.r_[np.arange(0,2,.5),np.arange(2,3,.25),np.arange(3,3.6,.125)]): put(clap(),t0+s*B,.16+.03*i)
        continue
    for k in([0,1.5,2.75] if b%2==0 else[0,.75,2.5]): put(kick(),t0+k*B,.80)
    if b%2==0: put(sub(root[c],1.4*B),t0,.62); put(sub(root[c],1.1*B),t0+1.5*B,.6); put(sub(root[c]+12,1.2*B,root[c]),t0+2.75*B,.52)
    else: put(sub(root[c],.7*B),t0,.6); put(sub(root[c],1.6*B),t0+.75*B,.6); put(sub(root[c],1.4*B,root[c]+7),t0+2.5*B,.56)
    put(clap(),t0+2*B,.62)
    s=0.
    while s<4:
        r=.25
        if b%4==1 and 3<=s: r=1/12
        if b%4==3 and 1.5<=s<2: r=.125
        put(hat(.028),t0+s*B,.26*(1 if s%.5==0 else .62),.25); s+=r
    if b%4==3: put(hat(.2),t0+3.5*B,.2,-.2)
if bars>4:
    t=T(2.2); put(lp(rng.normal(size=len(t)),5000)*np.exp(-t*1.7),4*bar,.22); t=T(2*bar); x=bp(rng.normal(size=len(t)),500,6000)*(t/t[-1])**3; put(x,2*bar,.14)
m=np.stack([L,R],1); m=np.tanh(m*1.05)*.92; m[-int(.3*SR):]*=np.linspace(1,0,int(.3*SR))[:,None]
w=wave.open(sys.argv[1],'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(SR); w.writeframes((m*32767).astype('<i2').tobytes())
