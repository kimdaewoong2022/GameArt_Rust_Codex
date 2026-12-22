// Export the selected ComfyUI subgraph as API JSON, preserving original IDs
// and link slots. Never load a third-party template from the desktop app.
// node scripts/export-workflow.mjs .runtime/template.json
// node scripts/export-workflow.mjs .runtime/edit-template.json
import { readFileSync, writeFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import assert from 'node:assert/strict'

const sha = bytes => createHash('sha256').update(bytes).digest('hex')
const bytes = readFileSync(process.argv[2] ?? '.runtime/template.json')
const edit = sha(bytes) === '057c07ec9e0b639fc445746f65f14100b273999d7638931fc9197f42cc280f2e'
if (!edit) assert.equal(sha(bytes), '3807a793fc611613536cdd2dec6eb6387e7d8066965acdd9ba71446913f854ef')
const template = JSON.parse(bytes)
const name = (edit ? 'Image Edit' : 'Text to Image') + ' (FLUX.2 Klein 4B Distilled)'
const graph = template.definitions.subgraphs.find(g =>
  g.name === name && !g.inputs.some(input => input.name === 'image_1'))
const group = template.nodes.find(n => n.type === graph.id)
if (edit) assert.equal(group.mode, 0)
const nodeId = n => group.id + ':' + n
const byType = type => nodeId(graph.nodes.find(n => n.type === type).id)
const source = template.nodes.find(n => n.id === template.links.find(l => l[0] === group.inputs[edit ? 1 : 0].link)[1])
const save = template.nodes.find(n => n.id === template.links.find(l => l[0] === group.outputs[0].links[0])[3])
assert.equal(source.type, edit ? 'LoadImage' : 'PrimitiveStringMultiline')
assert.equal(save.type, 'SaveImage')
const out = graph.links.find(l => graph.outputs[0].linkIds.includes(l.id))
const api = {
  [source.id]: { class_type: source.type, inputs: edit ? { image: '' } : { value: '' } },
  [save.id]: { class_type: save.type, inputs: { images: [nodeId(out.origin_id),out.origin_slot], filename_prefix: 'gameart' } }
}
const widgets = {
  KSamplerSelect: ['sampler_name'], EmptyFlux2LatentImage: ['width','height','batch_size'],
  PrimitiveInt: ['value'], RandomNoise: ['noise_seed'], UNETLoader: ['unet_name','weight_dtype'],
  CLIPLoader: ['clip_name','type','device'], VAELoader: ['vae_name'], CFGGuider: ['cfg'],
  CLIPTextEncode: ['text'], Flux2Scheduler: ['steps','width','height'],
  ImageScaleToTotalPixels: ['upscale_method','megapixels','resolution_steps'],
}
for (const node of graph.nodes) {
  // Keep reference aspect ratio, but size both scheduler and output latent
  // from the requested canvas instead of copying the input dimensions.
  if (edit && node.type === 'GetImageSize') continue
  const inputs = Object.fromEntries((widgets[node.type] ?? []).map((key, i) => [key,node.widgets_values[i]]))
  for (const input of node.inputs) {
    const edge = graph.links.find(l => l.id === input.link)
    if (edit && ['width','height'].includes(input.name)) {
      assert.equal(nodeId(edge.origin_id), byType('GetImageSize'))
      continue
    }
    if (edge.origin_id >= 0) inputs[input.name] = [nodeId(edge.origin_id),edge.origin_slot]
    else if (!edit && input.name === 'text') inputs.text = [String(source.id),0]
    else if (edit && input.name === 'image') inputs.image = [String(source.id),0]
    else assert.ok(Object.hasOwn(inputs,input.name))
  }
  if (edit && node.type === 'UNETLoader') {
    // The 4B distilled template defaults to FP8. Use our verified original 4B.
    assert.equal(inputs.unet_name, 'flux-2-klein-4b-fp8.safetensors')
    inputs.unet_name = 'flux-2-klein-4b.safetensors'
  }
  if (edit && node.type === 'CLIPTextEncode') inputs.text = ''
  if (edit && node.type === 'ImageScaleToTotalPixels') inputs.resolution_steps = 16
  if (node.type === 'RandomNoise') inputs.noise_seed = 0
  api[nodeId(node.id)] = { class_type: node.type, inputs }
}
const json = value => JSON.stringify(value,null,2) + '\n'
const exported = json(api)
const path = edit ? 'workflows/edit_v1' : 'workflows/text_v1'
writeFileSync(path + '.json', exported)
const manifest = {
  source: 'https://github.com/Comfy-Org/workflow_templates/blob/0805a5fd8701985515e2893b040d670e897ebdcd/templates/image_flux2_klein_' +
    (edit ? 'image_edit_4b_distilled.json' : 'text_to_image.json'),
  sourceSha256: sha(bytes), sha256: sha(exported), comfyVersion: '0.49.0',
  output: String(save.id),
  patches: {
    prompt: edit ? [byType('CLIPTextEncode'),'text','STRING',1,4000] : [String(source.id),'value','STRING',1,4000],
    prefix: [String(save.id),'filename_prefix','STRING',1,100],
    seed: [byType('RandomNoise'),'noise_seed','INT',0,'18446744073709551615'],
    ...(edit && {
      reference: [String(source.id),'image','STRING',48,48],
      schedulerWidth: [byType('Flux2Scheduler'),'width','INT',512,1536],
      schedulerHeight: [byType('Flux2Scheduler'),'height','INT',512,1536],
    }),
    ...Object.fromEntries(['width','height'].map(key => {
      const latent = byType('EmptyFlux2LatentImage')
      return [key, edit ? [latent,key,'INT',512,1536] : [api[latent].inputs[key][0],'value','INT',512,1536]]
    })),
  },
  nodes: Object.fromEntries(Object.entries(api).map(([id,n])=>[id,n.class_type])),
}
writeFileSync(path + '.manifest.json', json(manifest))
console.log(manifest.sha256)
if (edit) {
  // Generate the low-memory variant from the same verified source. Keep all
  // node IDs and transform wiring compatible with the original edit recipe.
  const scale = api[byType('ImageScaleToTotalPixels')].inputs
  assert.equal(scale.megapixels, 1)
  scale.megapixels = 0.5
  const variant = json(api)
  const spec = { ...manifest, sha256: sha(variant), profile: 'edit_low_memory_v1' }
  writeFileSync('workflows/edit_low_memory_v1.json', variant)
  writeFileSync('workflows/edit_low_memory_v1.manifest.json', json(spec))
  console.log(spec.sha256)
}
