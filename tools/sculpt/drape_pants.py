"""Drapes the parachute pants with Blender's cloth solver so the folds are real.
usage: drape_pants.py <dancer.npz>   (edits pants in place)"""
import bpy, sys, numpy as np, time
T=time.time(); path=sys.argv[1]; d=dict(np.load(path)); bpy.ops.wm.read_factory_settings(use_empty=True); sc=bpy.context.scene
Z=lambda v:np.stack([v[:,0],-v[:,2],v[:,1]],1); Y=lambda v:np.stack([v[:,0],v[:,2],-v[:,1]],1)
def obj(n,v,f):
    m=bpy.data.meshes.new(n); m.from_pydata(v.tolist(),[],f.tolist()); m.update(); o=bpy.data.objects.new(n,m); sc.collection.objects.link(o); return o
v0,f0=d['pants_v'],d['pants_f']
o=obj('pants',Z(v0),f0); bpy.context.view_layer.objects.active=o; o.select_set(True)
r=o.modifiers.new('r','REMESH'); r.mode='VOXEL'; r.voxel_size=.0112; r.use_smooth_shade=True
bpy.ops.object.modifier_apply(modifier='r')
sm=o.modifiers.new('s','SMOOTH'); sm.iterations=4; bpy.ops.object.modifier_apply(modifier='s')
n=len(o.data.vertices); co=np.empty(n*3); o.data.vertices.foreach_get('co',co); co=co.reshape(-1,3); y=co[:,2]; lo,hi=y.min(),y.max()
print('cloth verts',n)
b=obj('body',Z(d['body_v']),d['body_t']); b.modifiers.new('c','COLLISION'); b.collision.thickness_outer=.012; b.collision.cloth_friction=8
g=o.vertex_groups.new(name='pin')
pin=np.clip((y-(hi-.055))/.03,0,1)+np.clip(((lo+.030)-y)/.02,0,1)
for i in np.nonzero(pin>0)[0]: g.add([int(i)],float(min(pin[i],1)),'REPLACE')
c=o.modifiers.new('cl','CLOTH'); s=c.settings; s.quality=7; s.mass=.16; s.air_damping=2.5
s.tension_stiffness=9; s.compression_stiffness=9; s.shear_stiffness=4; s.bending_stiffness=.09; s.tension_damping=8; s.compression_damping=8; s.shear_damping=8
s.vertex_group_mass='pin'; s.pin_stiffness=1; s.shrink_min=-.125; s.shrink_max=-.125
s.use_pressure=True; s.uniform_pressure_force=1.1
c.collision_settings.use_self_collision=True; c.collision_settings.self_distance_min=.004; c.collision_settings.distance_min=.006
N=34; c.point_cache.frame_end=N; sc.frame_end=N
for i in range(1,N+1): sc.frame_set(i)
ev=o.evaluated_get(bpy.context.evaluated_depsgraph_get()); m=bpy.data.meshes.new_from_object(ev)
o2=bpy.data.objects.new('x',m); sc.collection.objects.link(o2); bpy.context.view_layer.objects.active=o2
sb=o2.modifiers.new('s','SMOOTH'); sb.iterations=2; sb.factor=.35; o2.modifiers.new('t','TRIANGULATE')
ev=o2.evaluated_get(bpy.context.evaluated_depsgraph_get()); m=ev.to_mesh()
nv=len(m.vertices); v=np.empty(nv*3); m.vertices.foreach_get('co',v); nn=np.empty(nv*3); m.vertices.foreach_get('normal',nn)
f=np.empty(len(m.polygons)*3,int); m.polygons.foreach_get('vertices',f)
v,nn,f=Y(v.reshape(-1,3)),Y(nn.reshape(-1,3)),f.reshape(-1,3)
# Weights come from where each vertex was BEFORE the sim: cloth that crossed the centre line
# must keep following its own leg.
assert nv==n
from scipy.spatial import cKDTree
rest=Y(co); q=rest.copy(); q0=v0.copy(); crotch=d['joints'][list(map(str,d['bones'])).index('LeftUpLeg'),1]-.07
for a_ in(q,q0): a_[:,0]+=np.where(a_[:,1]<crotch,np.sign(a_[:,0])*.3,0)
dd,i=cKDTree(q0).query(q,k=8); w=1/(dd+.004); w/=w.sum(1,keepdims=True)
d['pants_w']=np.einsum('mk,mkb->mb',w,d['pants_w'][i]).astype(np.float32); d['pants_l']=(d['pants_l'][i]*w).sum(1)
d['pants_v'],d['pants_f'],d['pants_n']=v,f,nn
np.savez(path,**d); print('pants',len(v),len(f),'%.1fs'%(time.time()-T))
