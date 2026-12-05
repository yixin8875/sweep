export type PlanetName = 'earth' | 'mars' | 'mercury' | 'jupiter' | 'sun'

interface PlanetProps {
  name: PlanetName
  size: number
  className?: string
}

export function Planet({ name, size, className }: PlanetProps): JSX.Element {
  return (
    <div
      className={className ? `planet-wrap ${className}` : 'planet-wrap'}
      style={{ width: size, height: size }}
    >
      <div className="planet-glow" />
      <img className="planet-img" src={`planets/${name}.webp?v=7`} alt="" draggable={false} />
    </div>
  )
}
