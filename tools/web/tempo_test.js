// Checks the tempo finder of web/index.html. usage: node tempo_test.js <dir with name_BPM.wav> web/index.html
const fs=require('fs'),dir=process.argv[2],html=fs.readFileSync(process.argv[3],'utf8');
const i=html.indexOf('function tempo('),j=html.indexOf("$('own').onchange"); const tempo=new Function(html.slice(i,j)+';return tempo')();
let bad=0,off=0; const lead={boombap:.31,trap:.12,phonk:.5};
for(const f of fs.readdirSync(dir).filter(f=>f.endsWith('.wav')).sort()){ const b=fs.readFileSync(dir+'/'+f); let o=12; while(b.toString('latin1',o,o+4)!=='data')o+=8+b.readUInt32LE(o+4); const ch=b.readUInt16LE(22),sr=b.readUInt32LE(24),n=Math.min(b.readUInt32LE(o+4),b.length-o-8)/2/ch|0; const L=new Float32Array(n); for(let k=0;k<n;k++)L[k]=b.readInt16LE(o+8+k*2*ch)/32768;
 const want=+f.match(/_([\d.]+)\.wav/)[1],t0=Date.now(),t=tempo(L,L,sr),r=t.bpm/want; const ok=Math.abs(r-1)<.001,oct=Math.abs(r-.5)<.001||Math.abs(r-2)<.002; if(!ok&&!oct)bad++; const p=60/t.bpm, e=(((t.first-(lead[f.split('_')[0]]||0))/p+.5)%1+1)%1-.5; if(Math.abs(e)>.12)off++;
 console.log((ok?'ok  ':oct?'half':'BAD ')+f.padEnd(24),t.bpm,'beat off by',e.toFixed(2),(Date.now()-t0)+' ms') }
console.log(off+' off the beat;',bad?'FAILED '+bad:'all good');
