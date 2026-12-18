# Reference measurements

measure.py checks hashes, imports six references through stdio, inspects mesh objects and submits derived blockouts. measurements.json contains the results. These boxes capture extents but lose concavity, joints and ornament. Full OBJ extents include rig helpers, so the procedural face uses isolated group measurements from makehuman_landmarks.json. Eye separation starts at 0.2675 of crown-to-jaw height and increases with stylization.

The local VRMs show that rigs and many expression targets can coexist with low triangle counts. Our generated bodies have neither. Additional triangles in the straight haircut buy visible strand separation, with no benefit to deformation. Prioritize better lid loops and skinning before raising body density.
