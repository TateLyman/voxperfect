"""Writes a few synthetic songs named after their tempo, for tempo_test.js. usage: cd <dir>; python3 tempo_songs.py"""
import numpy as np, wave, sys
SR=44100; rng=np.random.default_rng(1)
T=lambda d:np.arange(int(d*SR))/SR
kick=lambda:np.sin(2*np.pi*np.cumsum(48+160*np.exp(-T(.25)*40))/SR)*np.exp(-T(.25)*12)
snare=lambda:rng.normal(size=int(.2*SR))*np.exp(-T(.2)*20)*.4
hat=lambda:np.diff(rng.normal(size=int(.06*SR)+1))*np.exp(-T(.06)*60)*.2
def bass(m,d): t=T(d); return np.sign(np.sin(2*np.pi*m*t))*.25*np.exp(-t*3)
def song(name,bpm,K,S_,H,B,swing=0,lead=0.0,secs=75):
    q=60/bpm; N=int(secs*SR); x=rng.normal(size=N)*.002
    def put(s,t):
        i=max(0,int(t*SR))
        if i<N: n=min(len(s),N-i); x[i:i+n]+=s[:n]
    b=0
    while b*4*q<secs:
        for lst,f in((K,kick),(S_,snare),(H,hat)):
            for o in lst:
                if f is hat and rng.random()<.1: continue
                o2=o+(swing if abs((o*4)%2-1)<1e-6 else 0); put(f(),lead+(b*4+o2)*q+rng.normal()*.002)
        for o,m,d in B: put(bass(m*[1,1,.84,.75][b%4],d*q),lead+(b*4+o)*q)
        b+=1
    x=np.tanh(x); w=wave.open(name,'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(SR); w.writeframes((x*30000).astype('<i2').tobytes())
e8=[i/2 for i in range(8)]; e16=[i/4 for i in range(16)]
song('house_124.wav',124,[0,1,2,3],[1,3],[.5,1.5,2.5,3.5],[(.5,55,.4),(1.5,55,.4),(2.75,65,.4)])
song('boombap_88.5.wav',88.5,[0,1.5,2.25],[1,3],e8,[(0,49,1),(1.5,49,.7),(2.25,58,.7)],swing=.08,lead=.31)
song('trap_146.wav',146,[0,.75,2.5],[2],e8+[3.25,3.75],[(0,41,1.5),(2.5,41,1)],lead=.12)
song('drill_142.wav',142,[0,1.5,2.25],[1.5,3.5],[0,.75,1.5,2,2.75,3.5],[(0,44,1.2),(1.5,52,.6),(2.75,41,1)])
song('dembow_96.wav',96,[0,1,2,3],[.75,1.5,2.75,3.5],e8,[(0,49,.7),(1.5,49,.5),(2,55,.7)])
song('dnb_174.wav',174,[0,2.5],[1,3],e8,[(0,43,1),(2.5,43,1)])
song('phonk_130.7.wav',130.7,[0,.75,1.5,2.75],[1,3],e16,[(0,52,.6),(.75,52,.6),(1.5,62,.6)],lead=.5)
