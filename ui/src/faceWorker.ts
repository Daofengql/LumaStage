import { FaceLandmarker } from '@mediapipe/tasks-vision'
import { faceReference, toFaceFrame } from './faceFrame'

let tracker: FaceLandmarker
self.onmessage = async ({ data }) => {
  try {
    if (data.model) {
      tracker = await FaceLandmarker.createFromOptions(data.wasm, {
        baseOptions: { modelAssetBuffer: data.model },
        runningMode: 'VIDEO',
        numFaces: 1,
        outputFaceBlendshapes: true,
        outputFacialTransformationMatrixes: true,
      })
      self.postMessage({ ready: true })
    } else {
      const result = tracker.detectForVideo(data.image, data.time)
      const frame = toFaceFrame(result)
      // This tiny reference must also be available when no preview is open.
      const face=data.hands && frame
        ? faceReference(result.faceLandmarks[0],data.image.width,data.image.height,data.time) : undefined
      if (data.preview) {
        const points = result.faceLandmarks[0]?.map(p => [p.x, p.y])
        self.postMessage({ frame, face, points, image: data.image }, { transfer: [data.image] })
      } else {
        self.postMessage({ frame, face })
      }
    }
  } catch (error) {
    console.error(error)
    self.postMessage({ error: true })
  } finally {
    data.image?.close()
  }
}
