"""Recreate the original CC0 demonstration assets. Only regeneration needs Pillow."""
from pathlib import Path
from math import pi, sin, cos, sqrt
import json
import struct

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1] / 'examples' / 'avatars'


def dump(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def manifest(name, label, roles, face, bust=False):
    view = {"id": "close", "label": "胸像", "target": [0, 1.4, 0], "distance": 1.95}
    wide = {"id": "wide", "label": "全身", "target": [0, 1, 0], "distance": 3.45}
    return {
        "schema_version": 2, "id": name, "name": label, "version": "1.0.0",
        "author": "LumaStage", "license": "CC0-1.0", "kind": "glb",
        "preview": "preview.png", "model": "model.glb",
        "camera_presets": [view] if bust else [wide, view],
        "views": {"bust": "close", "pet": "close" if bust else "wide", **({} if bust else {"full_body": "wide"})},
        "rig": {
            "humanoid": roles,
            "torso": [{"bone": roles["spine"], "weight": 1}, {"bone": roles["chest"], "weight": 2}],
            "face": [{"channel": name, "morph": morph} for name, morph in face.items()]
        },
        "toggles": [{"id": "badge", "label": "胸针", "meshes": ["badge"]}],
        "expressions": [{"id": "wink", "label": "眨眼", "morphs": {face["blink_left"]: 1}}],
        "actions": [{"id": "greet", "label": "打招呼", "duration": 1.4, "tracks": [
            {"kind": "rotation", "bone": roles["head"], "keys": [
                {"t": t, "degrees": [0, 0, v]} for t, v in [(0, 0), (.35, -13), (.76, 9), (1.4, 0)]
            ]},
            {"kind": "morph", "morph": face["blink_right"], "keys": [
                {"t": t, "weight": v} for t, v in [(0, 0), (.3, 1), (.52, 0), (1.4, 0)]
            ]}
        ]}],
        "pet": {"tap_action": "greet", "idle_actions": ["@tilt", "@nod"] if bust else ["@wave", "@tilt", "greet"], "interval_s": 18}
    }


class Mesh:
    """Small embedded glTF writer with one skin and ellipsoidal parts."""
    def __init__(self, prefix='axis'):
        self.prefix = prefix
        self.data = bytearray()
        self.nodes, self.roles, self.centers = [], {}, {}
        self.buffers, self.accessors, self.meshes, self.mats = [], [], [], []
        self.parts = []

    def joint(self,role,parent,x,y,z=0):
        center = (x,y,z)
        base = self.centers.get(parent,(0,0,0))
        if parent:
            self.nodes[list(self.roles).index(parent)].setdefault("children",[]).append(len(self.nodes))
        name = f'{self.prefix}.{len(self.nodes):02}'
        self.roles[role], self.centers[role] = name, center
        self.nodes.append({"name":name,"translation":[a-b for a,b in zip(center,base)]})

    def acc(self,values,kind,fmt='f',bounds=False):
        while len(self.data)%4:
            self.data.append(0)
        start = len(self.data)
        for row in values:
            self.data.extend(struct.pack('<'+fmt*len(row),*row))
        self.buffers.append({"buffer":0,"byteOffset":start,"byteLength":len(self.data)-start})
        acc = {"bufferView":len(self.buffers)-1,"count":len(values),"type":kind,"componentType":5126 if fmt=='f' else 5123}
        if bounds:
            acc.update(min=list(map(min,zip(*values))),max=list(map(max,zip(*values))))
        self.accessors.append(acc)
        return len(self.accessors)-1

    def part(self,name,role,center,radii,color,target=None,scale=1):
        self.parts.append((name,role,center,radii,color,target,scale))

    def build(self,root):
        count = len(self.nodes)
        matrices = [[1.,0,0,0,0,1.,0,0,0,0,1.,0,-x,-y,-z,1.] for x,y,z in self.centers.values()]
        skin = {"inverseBindMatrices":self.acc(matrices,'MAT4'),"joints":list(range(count))}
        for name,role,center,radii,color,target,scale in self.parts:
            pos,norm,idx = [],[],[]
            for j in range(17):
                t = pi*j/16
                for i in range(25):
                    p = 2*pi*i/24
                    n = [sin(t)*cos(p),cos(t),sin(t)*sin(p)]
                    pos.append([c+a*r for a,r,c in zip(n,radii,center)])
                    normal = [a/r for a,r in zip(n,radii)]
                    length = sqrt(sum(v*v for v in normal))
                    norm.append([v/length for v in normal])
                    if i and j:
                        k = j*25+i
                        idx.extend([(a,) for a in [k-26,k-25,k,k-26,k,k-1]])
            rgba = [(int(color[i:i+2],16)/255)**2.2 for i in [0,2,4]]+[1]
            mat = {"name":"paint_"+color,"pbrMetallicRoughness":{"baseColorFactor":rgba,"metallicFactor":0}}
            if mat not in self.mats:
                self.mats.append(mat)
            attrs = {"POSITION":self.acc(pos,'VEC3',bounds=True),"NORMAL":self.acc(norm,'VEC3'),
                     "JOINTS_0":self.acc([[list(self.roles).index(role),0,0,0]]*len(pos),'VEC4','H'),
                     "WEIGHTS_0":self.acc([[1,0,0,0]]*len(pos),'VEC4')}
            primitive = {"attributes":attrs,"indices":self.acc(idx,'SCALAR','H'),"material":self.mats.index(mat)}
            mesh = {"name":name,"primitives":[primitive]}
            if target:
                deltas = [[0,(y-center[1])*(scale-1),0] for x,y,z in pos]
                primitive["targets"] = [{"POSITION":self.acc(deltas,'VEC3',bounds=True)}]
                mesh["extras"] = {"targetNames":[target]}
            self.nodes.append({"name":name,"mesh":len(self.meshes),"skin":0})
            self.meshes.append(mesh)
        while len(self.data)%4:
            self.data.append(0)
        doc = {"asset":{"version":"2.0","generator":"LumaStage samples"},"scene":0,
               "scenes":[{"nodes":[0]+list(range(count,len(self.nodes)))}],
               "nodes":self.nodes,"skins":[skin],"buffers":[{"byteLength":len(self.data)}],
               "bufferViews":self.buffers,"accessors":self.accessors,"materials":self.mats,"meshes":self.meshes}
        body = json.dumps(doc,separators=(',',':')).encode()
        body += b' '*(-len(body)%4)
        (root/'model.glb').write_bytes(struct.pack('<4sIIII',b'glTF',2,28+len(body)+len(self.data),len(body),0x4E4F534A)
                                       +body+struct.pack('<II',len(self.data),0x004E4942)+self.data)


def robot(bust):
    root = ROOT / ('nova-studio' if bust else 'nova-motion')
    root.mkdir(parents=True,exist_ok=True)
    m = Mesh()
    shell, navy, accent, light = 'F5ECDB','143552',('FF875F' if bust else '5BD9C3'),'B3FFF0'
    if not bust:
        m.joint('hips',None,0,.80)
        m.part('belt','hips',(0,.8,0),(.22,.13,.145),navy)
    m.joint('spine','hips' if not bust else None,0,.87)
    m.joint('chest','spine',0,1.10)
    m.joint('neck','chest',0,1.25)
    m.joint('head','neck',0,1.35)
    m.part('torso','spine',(0,.98,0),(.238,.235,.18),accent)
    m.part('mantle','chest',(0,1.1,0),(.27,.18,.193),shell)
    m.part('badge','chest',(0,1.075,.18),(.064,.064,.02),accent)
    m.part('scarf','neck',(0,1.27,0),(.22,.079,.165),navy)
    m.part('helmet','head',(0,1.58,0),(.385,.315,.285),shell)
    m.part('visor','head',(0,1.575,.196),(.325,.204,.14),navy)
    m.part('mouth','head',(0,1.505,.331),(.044,.009,.008),light,'talk',3.7)
    # The full-body example has a free spring antenna, outside the humanoid map.
    m.part('stem','head' if bust else 'antenna',(0,1.897,0),(.017,.075,.017),navy)
    m.part('beacon','head' if bust else 'tip',(0,1.957,0),(.045,.043,.045),accent)
    for side,d in [('left',1),('right',-1)]:
        m.part(side+'_ear','head',(.365*d,1.575,0),(.065,.11,.096),accent)
        m.part(side+'_eye','head',(.127*d,1.607,.323),(.032,.057,.014),light,'lid_'+side,.15)
        m.part(side+'_dot','head',(.188*d,1.535,.308),(.038,.012,.01),accent)
        if bust:
            m.part(side+'_cap','chest',(.245*d,1.086,0),(.087,.10,.09),accent)
            continue
        upper,lower,hand = (side+'_'+r for r in ['upper_arm','lower_arm','hand'])
        thigh,calf,foot = (side+'_'+r for r in ['upper_leg','lower_leg','foot'])
        m.joint(upper,'chest',d*.255,1.12)
        m.joint(lower,upper,d*.32,.905)
        m.joint(hand,lower,d*.34,.7)
        m.joint(thigh,'hips',d*.122,.812)
        m.joint(calf,thigh,d*.13,.49)
        m.joint(foot,calf,d*.144,.17)
        m.part(upper,upper,(d*.287,1.02,0),(.079,.165,.082),navy)
        m.part(lower,lower,(d*.335,.805,0),(.084,.15,.087),shell)
        m.part(hand,hand,(d*.343,.646,0),(.082,.09,.088),accent)
        m.part(thigh,thigh,(d*.126,.63,0),(.091,.207,.094),navy)
        m.part(calf,calf,(d*.136,.34,0),(.10,.194,.104),shell)
        m.part(foot,foot,(d*.147,.119,.042),(.127,.085,.168),accent)
        m.part(side+'_sole',foot,(d*.147,.067,.042),(.121,.04,.16),navy)
    humanoid = m.roles.copy()
    if not bust:
        m.joint('antenna','head',0,1.842)
        m.joint('tip','antenna',0,1.957)
    m.build(root)
    data=manifest(root.name,'星芽 · 胸像' if bust else '星芽 · 动捕',humanoid,
                  {'blink_left':'lid_left','blink_right':'lid_right','jaw_open':'talk'},bust=bust)
    if not bust:
        data['first_person'] = {'eye_offset_m': [0, .257, .323]}
        data['materials']='materials.json'
        dump(root/'materials.json',[{"name":"paint_"+accent,"direct_roughness":.42,"spec_str":.5}])
        data['physics']='physics.json'
        dump(root/'physics.json',{
            "version": 1,
            "colliders": [{"id": "helmet", "shape": "sphere", "bone": m.roles["head"],
                           "offset": [0, .23, 0], "radius": .315}],
            "phys_bones": [{
                "label": "信号灯天线", "root_bone": m.roles["antenna"],
                "pull": .53, "spring": .62, "gravity": .015, "immobile": .2,
                "stiffness": .35, "max_angle_deg": 28,
                "radius_curve": [.043, .043, .043], "colliders": ["helmet"]
            }],
            "constraints": []
        })
    dump(root/'manifest.json',data)
    poster(m, root, bust)


def orbit():
    """A long-limbed second rig with toes, offsets in depth and an angled view."""
    root = ROOT / 'orbit-step'
    root.mkdir(parents=True, exist_ok=True)
    m = Mesh('joint')
    ink, cream, coral, gold = '282743', 'FFF1D6', 'F46558', 'FFBA47'
    m.joint('hips',None,0,.89)
    m.joint('spine','hips',0,.95)
    m.joint('chest','spine',0,1.23,-.03)
    m.joint('neck','chest',0,1.37,-.02)
    m.joint('head','neck',0,1.46,0)
    m.part('waist','hips',(0,.9,0),(.182,.105,.129),ink)
    m.part('suit','spine',(0,1.068,0),(.174,.20,.139),coral)
    m.part('coat','chest',(0,1.214,-.01),(.223,.167,.154),cream)
    m.part('collar','neck',(0,1.39,0),(.177,.068,.141),ink)
    m.part('badge','chest',(0,1.224,.14),(.046,.046,.017),gold)
    m.part('head','head',(0,1.62,0),(.28,.246,.221),coral)
    m.part('mask','head',(0,1.593,.097),(.254,.187,.162),cream)
    m.part('mouth','head',(0,1.537,.252),(.037,.009,.009),ink,'voice',3.2)
    for side,d in [('left',1),('right',-1)]:
        def joint(name,parent,x,y,z):
            m.joint(side+'_'+name, parent if parent in ('hips','chest') else side+'_'+parent, d*x,y,z)
        def part(name,role,x,y,z,radii,color,*args):
            m.part(side+'_'+name,role if role=='head' else side+'_'+role,(d*x,y,z),radii,color,*args)
        part('ear','head',.156,1.829,-.016,(.073,.147,.069),ink)
        part('ear_pad','head',.156,1.845,.025,(.049,.103,.042),gold)
        part('eye','head',.096,1.616,.243,(.027,.044,.015),ink,'close_'+side,.12)
        part('cheek','head',.151,1.565,.225,(.037,.014,.01),coral)
        part('speaker','head',.264,1.60,0,(.055,.095,.087),gold)
        joint('upper_arm','chest',.219,1.25,-.015)
        joint('lower_arm','upper_arm',.261,.987,-.054)
        joint('hand','lower_arm',.276,.764,.033)
        joint('upper_leg','hips',.095,.896,0)
        joint('lower_leg','upper_leg',.097,.516,.054)
        joint('foot','lower_leg',.109,.142,-.014)
        joint('toes','foot',.132,.069,.141)
        part('shoulder','upper_arm',.22,1.246,-.015,(.081,.087,.089),coral)
        part('sleeve','upper_arm',.244,1.111,-.035,(.056,.152,.064),ink)
        part('elbow','lower_arm',.261,.987,-.054,(.066,.064,.07),gold)
        part('cuff','lower_arm',.271,.875,-.01,(.075,.139,.093),cream)
        part('glove','hand',.276,.721,.033,(.049,.066,.068),coral)
        # Movable glove segments. The two palms face inward and slightly
        # forward, so neither flexion nor spread uses a global joint axis.
        for digit,offset,height,lengths in [
            ('index',  .041,.679,(.035,.025,.020)),
            ('middle', .014,.677,(.038,.027,.022)),
            ('ring',  -.014,.678,(.035,.025,.021)),
            ('little',-.041,.686,(.028,.019,.017)),
        ]:
            x,z=.276+offset*.5,.033+offset*sqrt(.75)
            parent='hand'
            for section,length in zip(('proximal','intermediate','distal'),lengths):
                role=digit+'_'+section
                joint(role,parent,x,height,z)
                color=gold if section=='distal' else coral
                part(role,role,x,height-length/2,z,(.0135,length/2+.009,.0135),color)
                height-=length
                parent=role
        parent='hand'
        for i,section in enumerate(('proximal','intermediate','distal')):
            role='thumb_'+section
            x,y,z=.251-i*.006,.741-i*.016,.077+i*.017
            joint(role,parent,x,y,z)
            part(role,role,x-.003,y-.008,z+.0085,(.018,.019,.019),gold)
            parent=role
        part('thigh','upper_leg',.096,.708,.027,(.073,.232,.086),ink)
        part('knee','lower_leg',.097,.516,.054,(.083,.084,.089),coral)
        part('pad','lower_leg',.097,.515,.125,(.046,.047,.024),gold)
        part('shin','lower_leg',.103,.32,.018,(.079,.186,.095),cream)
        part('ankle','foot',.109,.144,-.014,(.085,.094,.097),ink)
        part('boot','foot',.124,.085,.052,(.101,.074,.171),coral)
        part('toe','toes',.132,.071,.143,(.096,.061,.102),gold)
        part('sole','foot',.124,.043,.055,(.104,.038,.18),ink)
    m.build(root)
    data = manifest(root.name,'小轨 · 舞步',m.roles,
                    {'blink_left':'close_left','blink_right':'close_right','jaw_open':'voice'})
    data['version'] = '1.1.0'
    data['first_person'] = {'eye_offset_m': [0, .156, .243]}
    data['camera_presets'].append({'id':'angle','label':'斜侧面','target':[0,1,0],
                                   'distance':3.55,'yaw':.82,'pitch':.18})
    dump(root/'manifest.json',data)
    poster(m,root)


def poster(m, root, bust=False):
    # Orthographic artwork previews, in back-to-front order.
    poster=Image.new('RGB',(800,800),'#213952')
    draw=ImageDraw.Draw(poster)
    k=590 if bust else 372
    for name,role,(x,y,z),(rx,ry,rz),color,*_ in sorted(m.parts,key=lambda p:p[2][2]):
        cx,cy=400+k*x,400+k*((1.36 if bust else 1)-y)
        draw.ellipse((cx-k*rx,cy-k*ry,cx+k*rx,cy+k*ry),fill='#'+color)
    poster.resize((320,320),Image.Resampling.LANCZOS).save(root/'preview.png')


if __name__=='__main__':
    orbit()
    robot(False)
    robot(True)
