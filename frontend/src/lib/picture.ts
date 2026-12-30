/** The width and height of a saved profile picture, in pixels. */
const SIZE = 256

/** The middle of a photo as a small square, or nothing if it isn't an image. */
export async function cropPicture(file: File): Promise<Blob | null> {
  let image: ImageBitmap
  try {
    image = await createImageBitmap(file)
  } catch {
    return null
  }
  const side = Math.min(image.width, image.height)
  const canvas = document.createElement("canvas")
  canvas.width = canvas.height = SIZE
  const context = canvas.getContext("2d")
  if (!context) return null
  context.imageSmoothingQuality = "high"
  const [left, top] = [(image.width - side) / 2, (image.height - side) / 2]
  context.drawImage(image, left, top, side, side, 0, 0, SIZE, SIZE)
  image.close()
  // Browsers that can't make WebP make a PNG instead.
  return new Promise((done) => canvas.toBlob(done, "image/webp", 0.9))
}
