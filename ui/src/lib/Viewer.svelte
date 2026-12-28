<script lang="ts">
  import { onMount } from 'svelte'
  import * as T from 'three'
  import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js'
  import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
  import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js'

  let { src, label }: { src: string; label: string } = $props()
  let host = $state<HTMLDivElement>()
  let phase = $state<'load' | 'ok' | 'none'>('load')
  let show: ((u: string) => void) | null = null

  onMount(() => {
    const el = host!
    let r: T.WebGLRenderer
    try { r = new T.WebGLRenderer({ antialias: true, alpha: true }) }
    catch { phase = 'none'; return }
    r.setPixelRatio(Math.min(devicePixelRatio, 2))
    r.toneMapping = T.NeutralToneMapping
    r.toneMappingExposure = 1.05
    el.append(r.domElement)
    const scene = new T.Scene()
    const pm = new T.PMREMGenerator(r)
    const environment = new RoomEnvironment()
    const room = pm.fromScene(environment, 0.04)
    environment.dispose()
    pm.dispose()
    scene.environment = room.texture
    scene.environmentIntensity = 0.75
    const key = new T.DirectionalLight(0xfff1dd, 2.4)
    key.position.set(12, 26, 24)
    const rim = new T.DirectionalLight(0xff6a50, 1.8)
    rim.position.set(-18, 14, -20)
    scene.add(key, rim)
    const cam = new T.PerspectiveCamera(28, 1, 0.1, 900)
    const orbit = new OrbitControls(cam, r.domElement)
    orbit.enableDamping = true
    orbit.enablePan = false
    const reduced = matchMedia('(prefers-reduced-motion: reduce)')
    let animate = false
    let dirty = true
    let current = ''
    const invalidate = () => { dirty = true }
    orbit.addEventListener('change', invalidate)
    let mix: T.AnimationMixer | null = null
    let it: T.Object3D | null = null
    let turn = 0

    const empty = (o: T.Object3D) => o.traverse((x) => {
      if (!(x instanceof T.Mesh)) return
      if (x instanceof T.SkinnedMesh) x.skeleton.dispose()
      x.geometry.dispose()
      for (const m of [x.material].flat() as T.MeshStandardMaterial[]) { for (const v of Object.values(m)) if (v instanceof T.Texture) v.dispose(); m.dispose() }
    })
    show = (u) => {
      if (current === u) return
      current = u
      const mine = ++turn
      if (it) { scene.remove(it); empty(it); it = null }
      mix = null
      animate = false
      r.clear()
      phase = 'load'
      new GLTFLoader().load(u, (g) => {
        if (mine !== turn) { empty(g.scene); return }
        it = g.scene
        scene.add(it)
        it.traverse((x) => (x.frustumCulled = false))
        mix = new T.AnimationMixer(it)
        if (g.animations[0]) mix.clipAction(g.animations[0]).play()
        mix.update(0)
        it.updateMatrixWorld(true)
        const box = new T.Box3()
        const p = new T.Vector3()
        it.traverse((x) => {
          if (!(x instanceof T.SkinnedMesh)) return
          x.skeleton.update()
          const at = x.geometry.attributes.position
          for (let i = 0; i < at.count; i += Math.max(1, at.count >> 7)) box.expandByPoint(x.applyBoneTransform(i, p.fromBufferAttribute(at, i)).applyMatrix4(x.matrixWorld))
        })
        if (box.isEmpty()) box.setFromObject(it)
        if (box.isEmpty() || !Number.isFinite(box.min.x)) {
          scene.remove(it)
          empty(it)
          it = null
          mix = null
          phase = 'none'
          return
        }
        const s = box.getSize(new T.Vector3())
        const c = box.getCenter(new T.Vector3())
        const far = Math.max(s.y, s.x / Math.max(cam.aspect, 0.3)) / 2 / Math.tan((cam.fov * Math.PI) / 360) * 1.02 + s.z / 4
        orbit.target.copy(c)
        cam.position.set(c.x + far * 0.42, c.y + far * 0.1, c.z + far * 0.9)
        orbit.minDistance = far * 0.25
        orbit.maxDistance = far * 2.2
        orbit.update()
        animate = !!g.animations.length
        invalidate()
        phase = 'ok'
      }, undefined, () => { if (mine === turn) phase = 'none' })
    }
    const fit = () => { const w = el.clientWidth, h = el.clientHeight; if (w && h) { r.setSize(w, h); cam.aspect = w / h; cam.updateProjectionMatrix(); invalidate() } }
    const eye = new ResizeObserver(fit)
    eye.observe(el)
    fit()
    let was = performance.now()
    r.setAnimationLoop((now) => {
      const d = Math.min(0.1, Math.max(0, (now - was) / 1000))
      was = now
      if (!it || document.hidden) return
      const moving = animate && !reduced.matches && document.documentElement.dataset.motion !== 'off'
      if (moving) mix?.update(d)
      orbit.update()
      if (!moving && !dirty) return
      r.render(scene, cam)
      dirty = false
    })
    show(src)
    return () => { turn++; show = null; r.setAnimationLoop(null); eye.disconnect(); orbit.dispose(); if (it) empty(it); room.dispose(); r.dispose(); r.forceContextLoss(); r.domElement.remove() }
  })
  $effect(() => { const u = src; show?.(u) })
</script>

<div class="viewer" bind:this={host} role="img" aria-label={label}>
  {#if phase === 'load'}<p>Building the model</p>{:else if phase === 'none'}<p>This one can't be shown in 3D.</p>{/if}
</div>

<style>
  .viewer { position: relative; width: 100%; height: 100%; }
  .viewer :global(canvas) { position: absolute; inset: 0; display: block; cursor: grab; }
  .viewer :global(canvas:active) { cursor: grabbing; }
  p { position: absolute; left: 0; right: 0; top: 48%; text-align: center; color: var(--dust); }
</style>
